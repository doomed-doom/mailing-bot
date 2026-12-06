import React, { useEffect, useRef, useState } from 'react';
import { api } from './api.js';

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

export function WorkerPage({ id, feedback, attemptedProfiles }) {
  const [details, setDetails] = useState(null);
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

  return <>
    <header className="page-header">
      <PagePath label="Настройки рассылки" />
      <div className="page-title"><h1>Воркер <span className="worker-id">#{id}</span></h1><span className="badge worker-state worker-state--off">Выключен</span></div>
      <p>Сохранение настроек не запускает рассылку.</p>
    </header>
    {details ? <>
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
      <Settings id={id} details={details} initialFeedback={feedback} />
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

function Settings({ id, details, initialFeedback }) {
  const [group, setGroup] = useState(details.group_id ?? '');
  const [message, setMessage] = useState(details.message_text);
  const [unit, setUnit] = useState(details.interval_unit);
  const [interval, setInterval] = useState(details.interval_minutes == null ? '' : String(details.interval_minutes / details.interval_unit));
  const [saved, setSaved] = useState(details.group_id ?? '');
  const [feedback, setFeedback] = useState(initialFeedback);
  const [error, setError] = useState('');
  const [pending, setPending] = useState(false);

  async function submit(event) {
    event.preventDefault();
    setPending(true);
    setError('');
    setFeedback('');
    try {
      await api(`/workers/${id}/settings`, { method: 'POST', body: new URLSearchParams(new FormData(event.currentTarget)) });
      setSaved(group);
      setFeedback('Настройки сохранены.');
    } catch (error) {
      setError(error.message);
    } finally {
      setPending(false);
    }
  }

  return <section className="surface card" aria-labelledby="settings-title">
    <header className="section-header">
      <div><h2 id="settings-title">Параметры сообщения</h2><p>Укажи получателя, текст и интервал для этого аккаунта.</p></div>
      <span className="badge">{saved ? `Группа ${saved}` : 'Группа не привязана'}</span>
    </header>
    <form className="settings-form" onSubmit={submit}>
      <div className="field">
        <label htmlFor="group-id">ID группы Telegram</label>
        <input id="group-id" name="group_id" value={group} onChange={event => setGroup(event.target.value)} placeholder="-1001234567890" pattern="-[0-9]+" maxLength={20} aria-describedby="group-hint" />
        <small id="group-hint">Отрицательный ID. Пустое поле снимает привязку.</small>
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
        <small id="interval-hint">Целое число от 1. Пустое поле оставляет интервал незаданным.</small>
      </div>
      <footer className="form-actions">
        <button className="button" type="submit" disabled={pending}>{pending ? 'Сохраняем…' : 'Сохранить настройки'}</button>
        <span className={error ? 'form-error' : 'feedback'} role="status">{error || feedback}</span>
      </footer>
    </form>
  </section>;
}
