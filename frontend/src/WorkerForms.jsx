import React, { useEffect, useRef, useState } from 'react';
import { api } from './api.js';
import { DeliveryLog } from './DeliveryLog.jsx';
import { workerStatus } from './workerStatus.js';

export function WorkerCreate({ onCreated }) {
  const [files, setFiles] = useState([]);
  const [error, setError] = useState('');
  const [pending, setPending] = useState(false);

  function selectFiles(event) {
    const selected = Array.from(event.target.files);
    const sessionFiles = selected.filter(file => file.webkitRelativePath.split('/').length === 2
      && /^(key_data|[a-fA-F0-9]{16})s?$/.test(file.name));
    const message = selected.length && !sessionFiles.some(file => /^key_datas?$/.test(file.name))
      ? 'В корне нет файла ключа. Выбери саму папку tdata.' : '';
    event.target.setCustomValidity(message);
    setError(message);
    setFiles(sessionFiles);
  }

  async function submit(event) {
    event.preventDefault();
    setPending(true);
    setError('');
    try {
      const body = new FormData();
      for (const file of files) body.append('tdata', file, file.name);
      onCreated(await api('/workers/import', { method: 'POST', body }));
    } catch (error) {
      setError(error.message);
    } finally {
      setPending(false);
    }
  }

  return <>
    <header className="page-header">
      <PagePath label="Воркеры" />
      <div className="page-title"><h1>Создать воркера</h1></div>
      <p>Импорт аккаунта Telegram Desktop.</p>
    </header>
    <section className="surface card" aria-labelledby="import-title">
      <header className="section-header">
        <div><h2 id="import-title">Импорт сессии</h2><p id="tdata-hint">Выбери папку <code>tdata</code> своего аккаунта без локального пароля.</p></div>
      </header>
      <form className="settings-form" onSubmit={submit}>
        <div className="field">
          <label htmlFor="tdata-folder">Папка Telegram Desktop</label>
          <input id="tdata-folder" type="file" webkitdirectory="" multiple required aria-describedby="tdata-hint tdata-status" aria-invalid={Boolean(error)} onChange={selectFiles} />
          <p id="tdata-status" className="form-error" role="status" hidden={!error}>{error}</p>
        </div>
        <footer className="form-actions">
          <button className="button" type="submit" disabled={pending}>{pending ? 'Импортируем…' : 'Создать воркера'}</button>
          <a className="back-link" href="/" data-panel-link>Отмена</a>
        </footer>
      </form>
    </section>
  </>;
}

function PagePath({ label }) {
  return <div className="page-path">
    <span className="eyebrow">{label}</span>
    <a className="back-link" href="/" data-panel-link>На главную</a>
  </div>;
}

const workerTabs = [['account', 'Аккаунт'], ['logs', 'Логи']];

export function WorkerPage({ id, feedback, attemptedProfiles, status, onStatus }) {
  const { color, label } = workerStatus(status);
  const [details, setDetails] = useState(null);
  const [tab, setTab] = useState('account');
  const [logRevision, setLogRevision] = useState(0);
  const [error, setError] = useState('');
  const [profile, setProfile] = useState(null);
  const [profileError, setProfileError] = useState('');
  const [loadingProfile, setLoadingProfile] = useState(false);
  const profileRequest = useRef(null);

  async function refreshProfile() {
    if (profileRequest.current) return;
    const request = new AbortController();
    profileRequest.current = request;
    setLoadingProfile(true);
    setProfileError('');
    try {
      const data = await api(`/workers/${id}/profile`, { method: 'POST', signal: request.signal });
      if (!request.signal.aborted) setProfile(data);
    } catch (error) {
      if (!request.signal.aborted) setProfileError(error.message);
    } finally {
      if (profileRequest.current === request) {
        profileRequest.current = null;
        setLoadingProfile(false);
      }
    }
  }

  useEffect(() => {
    const controller = new AbortController();
    api(`/workers/${id}`, { signal: controller.signal }).then(data => {
      if (controller.signal.aborted) return;
      setDetails(data);
      setProfile(data.profile);
      if (data.profile?.first_name == null && !attemptedProfiles.has(id)) {
        attemptedProfiles.add(id);
        void refreshProfile();
      }
    }).catch(error => {
      if (!controller.signal.aborted) setError(error.message);
    });
    return () => {
      controller.abort();
      if (profileRequest.current) {
        attemptedProfiles.delete(id);
        profileRequest.current.abort();
        profileRequest.current = null;
      }
    };
  }, [id, attemptedProfiles]);

  function navigateTabs(event) {
    const tabs = Array.from(event.currentTarget.querySelectorAll('[role="tab"]'));
    const index = tabs.indexOf(event.target);
    if (index < 0) return;
    const next = { ArrowLeft: tabs[(index - 1 + tabs.length) % tabs.length], ArrowRight: tabs[(index + 1) % tabs.length], Home: tabs[0], End: tabs.at(-1) }[event.key];
    if (next) {
      event.preventDefault();
      next.focus();
    }
  }

  return <>
    <header className="page-header">
      <PagePath label="Настройки рассылки" />
      <div className="page-title"><h1>Воркер <span className="worker-id">#{id}</span></h1><span className={`badge worker-state worker-state--${color}`}>{label}</span></div>
    </header>
    {details ? <>
      <div className="worker-tabs" role="tablist" aria-label="Карточка воркера" onKeyDown={navigateTabs}>
        {workerTabs.map(([key, title]) => <button key={key} type="button" role="tab" id={`tab-${key}`} aria-controls={`panel-${key}`}
          aria-selected={tab === key} tabIndex={tab === key ? 0 : -1} onClick={() => setTab(key)}>{title}</button>)}
      </div>
      <div role="tabpanel" id="panel-account" aria-labelledby="tab-account" tabIndex={0} hidden={tab !== 'account'}>
        <section className="surface card profile-card" aria-labelledby="profile-title">
          <header className="section-header">
            <div>
              <h2 id="profile-title">Данные профиля</h2>
              {loadingProfile && <p role="status">Загружаем профиль…</p>}
              {profileError && <p className="form-error" role="status">{profileError}</p>}
            </div>
            <button className="button quiet" type="button" disabled={loadingProfile} onClick={refreshProfile}>Обновить профиль</button>
          </header>
          <ProfileFields id={id} profile={profile} />
        </section>
        <Settings id={id} details={details} initialFeedback={feedback} status={status} onStatus={onStatus}
          onSendComplete={() => setLogRevision(value => value + 1)} />
      </div>
      <div role="tabpanel" id="panel-logs" aria-labelledby="tab-logs" tabIndex={0} hidden={tab !== 'logs'}>
        {tab === 'logs' && <DeliveryLog id={id} revision={logRevision} />}
      </div>
    </> : <p role="status" className={error ? 'form-error' : 'runtime-note'}>{error || 'Загружаем настройки…'}</p>}
  </>;
}

function ProfileFields({ id, profile }) {
  const fields = [
    ...(profile?.first_name == null && profile?.name
      ? [['Имя и фамилия', profile.name]]
      : [['Имя', profile?.first_name], ['Фамилия', profile?.last_name]]),
    ['ID Telegram', id],
    ['Имя пользователя', profile?.username && `@${profile.username}`],
    ['Телефон', profile?.phone && `+${profile.phone.replace(/^\++/, '')}`],
  ];
  return <dl className="profile-fields">
    {fields.map(([label, value]) => <div key={label}>
      <dt>{label}</dt>
      <dd>{value || 'Не указано'}</dd>
    </div>)}
  </dl>;
}

function Settings({ id, details, initialFeedback, status, onStatus, onSendComplete }) {
  const [group, setGroup] = useState(details.group_id ?? '');
  const [message, setMessage] = useState(details.message_text);
  const [unit, setUnit] = useState(details.interval_unit);
  const [interval, setInterval] = useState(details.interval_minutes == null ? '' : String(details.interval_minutes / details.interval_unit));
  const intervalMinutes = interval === '' ? null : Number(interval) * unit;
  const [saved, setSaved] = useState({ group, message, intervalMinutes });
  const [feedback, setFeedback] = useState(initialFeedback);
  const [error, setError] = useState('');
  const [pending, setPending] = useState(false);
  const [sending, setSending] = useState(false);
  const [workerAction, setWorkerAction] = useState(false);
  const running = ['idle', 'active', 'stopping'].includes(status?.state);
  const sameMessage = saved.group === group && saved.message === message;
  const unchanged = sameMessage && saved.intervalMinutes === intervalMinutes;
  const canSend = Boolean(sameMessage && saved.group && saved.message.trim());
  const hasSchedule = Boolean(saved.group && saved.message.trim() && saved.intervalMinutes > 0);

  async function submit(event) {
    event.preventDefault();
    if (running && !unchanged && group && message.trim() && intervalMinutes > 0 && !window.confirm(`Применить новые параметры к запущенному воркеру? Отправка в чат ${group} начнётся через ${intervalMinutes} мин.`)) return;
    setPending(true);
    setError('');
    setFeedback('');
    try {
      await api(`/workers/${id}/settings`, { method: 'POST', body: new URLSearchParams(new FormData(event.currentTarget)) });
      setSaved({ group, message: message.replace(/\r\n/g, '\n'), intervalMinutes });
      setFeedback('Настройки сохранены.');
    } catch (error) {
      setError(error.message);
    } finally {
      setPending(false);
    }
  }

  async function sendNow() {
    const recipient = saved.group === id ? 'в «Избранное»' : `в чат ${saved.group}`;
    if (!canSend || pending || sending || !window.confirm(`Отправить сохранённое сообщение ${recipient}?`)) return;
    setSending(true);
    setError('');
    setFeedback('');
    try {
      const body = new URLSearchParams({ group_id: saved.group, message_text: saved.message });
      const result = await api(`/workers/${id}/send`, { method: 'POST', body });
      setFeedback(`Сообщение отправлено. ID: ${result.message_id}.`);
    } catch (error) {
      setError(error instanceof TypeError ? 'Связь с панелью прервалась. Проверь чат перед повтором.' : error.message);
    } finally {
      setSending(false);
      onSendComplete();
    }
  }

  async function toggleWorker() {
    if (workerAction || status?.state === 'stopping') return;
    if (!running && !unchanged) return;
    if (!running && hasSchedule && !window.confirm(`Запустить регулярную отправку в чат ${saved.group}? Первое сообщение уйдёт через ${saved.intervalMinutes} мин.`)) return;
    setWorkerAction(true);
    setError('');
    setFeedback('');
    try {
      const body = running ? undefined : new URLSearchParams({ message_text: saved.message });
      if (body && saved.group) body.set('group_id', saved.group);
      if (body && saved.intervalMinutes != null) body.set('interval_minutes', saved.intervalMinutes);
      const result = await api(`/workers/${id}/${running ? 'stop' : 'start'}`, { method: 'POST', body });
      onStatus(running ? 'stopping' : result.state);
    } catch (error) {
      setError(error.message);
    } finally {
      setWorkerAction(false);
    }
  }

  return <section className="surface card" aria-labelledby="settings-title">
    <header className="section-header">
      <div><h2 id="settings-title">Параметры сообщения</h2><p>Укажи получателя, текст и интервал для этого аккаунта.</p></div>
      <span className="badge">{saved.group ? (saved.group === id ? 'Избранное' : `Чат ${saved.group}`) : 'Чат не привязан'}</span>
    </header>
    <form className="settings-form" onSubmit={submit}>
      <div className="field">
        <label htmlFor="group-id">ID чата Telegram</label>
        <input id="group-id" name="group_id" value={group} onChange={event => setGroup(event.target.value)} placeholder="ID группы или пользователя" pattern="-?[0-9]+" maxLength={20} aria-describedby="group-hint" />
        <small id="group-hint">ID группы отрицательный, ID пользователя положительный. Свой ID отправляет в «Избранное». Пустое поле снимает привязку.</small>
      </div>
      <div className="field">
        <label htmlFor="message-text">Текст сообщения</label>
        <textarea id="message-text" name="message_text" rows={6} maxLength={4096} value={message} onChange={event => setMessage(event.target.value)} aria-describedby="message-hint" />
        <div className="field-meta"><small id="message-hint">До 4096 единиц UTF-16</small><span className="message-count" aria-hidden="true">{message.length} / 4096</span></div>
      </div>
      <div className="field">
        <label htmlFor="interval-value">Интервал следующей отправки</label>
        <div className="interval-controls">
          <input id="interval-value" name="interval_value" inputMode="numeric" pattern="[0-9]+" maxLength={10} value={interval} onChange={event => setInterval(event.target.value)} aria-describedby="interval-hint" />
          <select name="interval_unit" aria-label="Единица времени" value={unit} onChange={event => setUnit(Number(event.target.value))}>
            <option value="1">Минуты</option>
            <option value="60">Часы</option>
            <option value="1440">Дни</option>
          </select>
        </div>
        <small id="interval-hint">После запуска или изменения параметров воркер сначала ждёт этот интервал. Для разовой отправки интервал не нужен.</small>
      </div>
      <footer className="form-actions">
        <button className="button" type="submit" disabled={pending || sending}>{pending ? 'Сохраняем…' : 'Сохранить настройки'}</button>
        <button className="button quiet" type="button" disabled={!canSend || pending || sending} onClick={sendNow} aria-describedby="send-hint">{sending ? 'Отправляем…' : 'Отправить сейчас'}</button>
        <button className="button quiet" type="button" disabled={workerAction || status?.state === 'stopping' || (!running && (!unchanged || pending || sending))} onClick={toggleWorker} aria-describedby="schedule-hint">
          {status?.state === 'stopping' ? 'Останавливается…' : running ? 'Остановить воркер' : 'Запустить воркер'}
        </button>
        <span className={error ? 'form-error' : 'feedback'} role="status">{error || feedback}</span>
      </footer>
      <small id="send-hint">{canSend ? 'Для ЛС у воркера уже должен быть диалог с получателем, кроме «Избранного».' : 'Сначала сохрани ID чата и непустой текст.'}</small>
      <small id="schedule-hint">{status?.state === 'idle' ? 'Воркер включён, но не отправляет: задай чат, текст и интервал.' : 'Без чата, текста или интервала запущенный воркер не отправляет сообщения.'}</small>
      {status?.state === 'error' && <p className="form-error" role="status">Воркер остановлен: {status.message}</p>}
    </form>
  </section>;
}
