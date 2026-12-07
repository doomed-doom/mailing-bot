use std::{
    collections::HashMap,
    future::Future,
    sync::{Arc, Mutex},
    time::Duration,
};

use serde::Serialize;
use tokio::sync::{Semaphore, watch};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum WorkerStatus {
    #[default]
    Off,
    Idle,
    Active,
    Stopping,
    Error {
        message: String,
    },
}

impl WorkerStatus {
    fn running(&self) -> bool {
        matches!(self, Self::Idle | Self::Active | Self::Stopping)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Schedule {
    pub(crate) chat: i64,
    pub(crate) text: String,
    pub(crate) delay: Duration,
}

impl Schedule {
    fn status(schedule: &Option<Self>) -> WorkerStatus {
        if schedule.is_some() {
            WorkerStatus::Active
        } else {
            WorkerStatus::Idle
        }
    }
}

#[derive(Clone)]
enum Command {
    Run {
        schedule: Option<Schedule>,
        immediately: bool,
    },
    Stop,
}

struct Job {
    command: watch::Sender<Command>,
    status: watch::Receiver<WorkerStatus>,
}

impl Job {
    fn status(&self) -> WorkerStatus {
        let status = self.status.borrow().clone();
        if !status.running() {
            return status;
        }
        if self.command.is_closed() {
            return WorkerStatus::Error {
                message: "Фоновая задача неожиданно завершилась.".into(),
            };
        }
        if matches!(*self.command.borrow(), Command::Stop) {
            WorkerStatus::Stopping
        } else {
            status
        }
    }
}

pub(crate) struct Workers {
    jobs: Mutex<HashMap<i64, Job>>,
    pub(crate) sending: Arc<Semaphore>,
}

impl Default for Workers {
    fn default() -> Self {
        Self {
            jobs: Mutex::default(),
            sending: Arc::new(Semaphore::new(1)),
        }
    }
}

impl Workers {
    pub(crate) fn statuses(&self) -> HashMap<i64, WorkerStatus> {
        self.jobs
            .lock()
            .unwrap()
            .iter()
            .map(|(&id, job)| (id, job.status()))
            .collect()
    }

    pub(crate) fn start<F, Fut>(
        &self,
        id: i64,
        schedule: Option<Schedule>,
        send_immediately: bool,
        mut send: F,
    ) -> Option<WorkerStatus>
    where
        F: FnMut(Schedule) -> Fut + Send + 'static,
        Fut: Future<Output = Result<(), String>> + Send,
    {
        let mut jobs = self.jobs.lock().unwrap();
        if jobs.get(&id).is_some_and(|job| job.status().running()) {
            return None;
        }
        let initial = Schedule::status(&schedule);
        let (command, mut commands) = watch::channel(Command::Run {
            schedule,
            immediately: send_immediately,
        });
        let (status, receiver) = watch::channel(initial.clone());
        jobs.insert(
            id,
            Job {
                command,
                status: receiver,
            },
        );
        let sending = Arc::clone(&self.sending);
        tokio::spawn(async move {
            let mut first = true;
            let terminal = loop {
                let command = commands.borrow_and_update().clone();
                let Command::Run {
                    schedule,
                    immediately,
                } = command
                else {
                    break WorkerStatus::Off;
                };
                let immediate = std::mem::take(&mut first) && immediately;
                status.send_replace(Schedule::status(&schedule));
                let Some(schedule) = schedule else {
                    if commands.changed().await.is_err() {
                        break WorkerStatus::Off;
                    }
                    continue;
                };
                if !immediate {
                    tokio::select! {
                        biased;
                        changed = commands.changed() => {
                            if changed.is_err() { break WorkerStatus::Off; }
                            continue;
                        },
                        _ = tokio::time::sleep(schedule.delay) => {},
                    }
                }
                let permit = tokio::select! {
                    biased;
                    changed = commands.changed() => {
                        if changed.is_err() { break WorkerStatus::Off; }
                        continue;
                    },
                    permit = sending.acquire() => permit.expect("sending semaphore remains open"),
                };
                let result = send(schedule).await;
                drop(permit);
                if let Err(message) = result {
                    break WorkerStatus::Error { message };
                }
            };
            status.send_replace(terminal);
        });
        Some(initial)
    }

    pub(crate) fn configure(&self, id: i64, schedule: Option<Schedule>) {
        if let Some(job) = self.jobs.lock().unwrap().get(&id) {
            job.command.send_if_modified(|command| {
                if let Command::Run {
                    schedule: previous,
                    immediately,
                } = command
                    && *previous != schedule
                {
                    *previous = schedule;
                    *immediately = false;
                    return true;
                }
                false
            });
        }
    }

    pub(crate) fn forget(&self, id: i64) {
        if let Some(job) = self.jobs.lock().unwrap().remove(&id) {
            job.command.send_replace(Command::Stop);
        }
    }

    pub(crate) fn stop(&self, id: i64) {
        if let Some(job) = self.jobs.lock().unwrap().get(&id) {
            job.command.send_replace(Command::Stop);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use tokio::sync::oneshot;

    fn schedule(delay: Duration) -> Option<Schedule> {
        Some(Schedule {
            chat: -42,
            text: "test".into(),
            delay,
        })
    }

    #[tokio::test]
    async fn runs_once_at_a_time_and_reports_failure_after_stop_during_send() {
        let workers = Arc::new(Workers::default());
        let (began, started) = oneshot::channel();
        let (finish, finished) = oneshot::channel();
        let mut send_once = Some((began, finished));
        assert_eq!(
            workers.start(42, schedule(Duration::from_secs(60)), true, move |_| {
                let (began, finished) = send_once.take().unwrap();
                async move {
                    began.send(()).unwrap();
                    finished.await.unwrap()
                }
            }),
            Some(WorkerStatus::Active)
        );
        assert_eq!(workers.statuses()[&42], WorkerStatus::Active);
        assert!(
            workers
                .start(42, None, false, |_| async { unreachable!() })
                .is_none()
        );
        tokio::time::timeout(Duration::from_secs(1), started)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(workers.statuses()[&42], WorkerStatus::Active);
        workers.stop(42);
        assert_eq!(workers.statuses()[&42], WorkerStatus::Stopping);
        let mut status = workers.jobs.lock().unwrap()[&42].status.clone();
        finish.send(Err("Telegram error".into())).unwrap();
        status
            .wait_for(|state| matches!(state, WorkerStatus::Error { .. }))
            .await
            .unwrap();
        assert_eq!(
            workers.statuses()[&42],
            WorkerStatus::Error {
                message: "Telegram error".into()
            }
        );
    }

    #[tokio::test]
    async fn immediate_start_skips_only_the_first_delay() {
        let workers = Workers::default();
        let (sent, mut messages) = tokio::sync::mpsc::unbounded_channel();
        for (id, immediately) in [(42, true), (43, false)] {
            let sent = sent.clone();
            workers
                .start(
                    id,
                    schedule(Duration::from_secs(60)),
                    immediately,
                    move |_| {
                        let _ = sent.send(id);
                        async { Ok(()) }
                    },
                )
                .unwrap();
        }
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), messages.recv())
                .await
                .unwrap(),
            Some(42)
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(50), messages.recv())
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn missing_settings_pause_the_worker_without_turning_it_off() {
        let workers = Arc::new(Workers::default());
        let (send, mut received) = oneshot::channel::<()>();
        let mut send = Some(send);
        assert_eq!(
            workers.start(42, None, true, move |_| {
                let sent = send.take().unwrap();
                async move {
                    let _ = sent.send(());
                    Ok(())
                }
            }),
            Some(WorkerStatus::Idle)
        );
        let mut status = workers.jobs.lock().unwrap()[&42].status.clone();
        workers.configure(42, schedule(Duration::from_secs(60)));
        status
            .wait_for(|state| *state == WorkerStatus::Active)
            .await
            .unwrap();
        workers.configure(42, None);
        status
            .wait_for(|state| *state == WorkerStatus::Idle)
            .await
            .unwrap();
        workers.stop(42);
        status
            .wait_for(|state| *state == WorkerStatus::Off)
            .await
            .unwrap();
        assert!(received.try_recv().is_err());
    }
}
