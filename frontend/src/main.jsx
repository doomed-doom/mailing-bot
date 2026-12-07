import React, { useEffect, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { api } from './api.js';
import { WorkerCreate, WorkerPage } from './WorkerForms.jsx';
import { workerStatus } from './workerStatus.js';
import './panel.css';

const workerUrl = id => `/?worker=${id}#worker-settings`;
const createUrl = '/?create=true#worker-settings';

function App() {
  const [location, setLocation] = useState(window.location.search);
  const [workers, setWorkers] = useState([]);
  const [listStatus, setListStatus] = useState('Загружаем воркеров…');
  const [statuses, setStatuses] = useState({});
  const [statusError, setStatusError] = useState(false);
  const [result, setResult] = useState(null);
  const attemptedProfiles = useRef(new Set());
  const main = useRef(null);
  const params = new URLSearchParams(location);
  const selected = params.get('worker');
  const creating = !selected && params.get('create') === 'true';

  useEffect(() => {
    const controller = new AbortController();
    api('/workers', { signal: controller.signal }).then(ids => {
      setWorkers(current => [...new Set([...ids, ...current])].sort());
      setListStatus('');
    }).catch(error => {
      if (!controller.signal.aborted) setListStatus(error.message);
    });
    let pollTimer;
    async function pollStatuses() {
      try {
        setStatuses(await api('/worker-statuses', { signal: controller.signal }));
        setStatusError(false);
      } catch {
        if (!controller.signal.aborted) setStatusError(true);
      } finally {
        if (!controller.signal.aborted) pollTimer = setTimeout(pollStatuses, 2000);
      }
    }
    void pollStatuses();
    function onPop() {
      setResult(null);
      setLocation(window.location.search);
    }
    window.addEventListener('popstate', onPop);
    return () => {
      controller.abort();
      clearTimeout(pollTimer);
      window.removeEventListener('popstate', onPop);
    };
  }, []);

  function navigate(href, importResult = null) {
    const next = new URL(href, window.location.href);
    if (next.href !== window.location.href) window.history.pushState(null, '', next);
    setLocation(next.search);
    setResult(importResult);
    requestAnimationFrame(() => {
      main.current?.focus({ preventScroll: true });
      if (next.hash) main.current?.scrollIntoView();
      else window.scrollTo(0, 0);
    });
  }

  function onLink(event) {
    const link = event.target.closest('a[data-panel-link]');
    if (!link || event.defaultPrevented || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    navigate(link.href);
  }

  function onCreated(result) {
    setWorkers(ids => [...new Set([...ids, result.id])].sort());
    if (result.imported && new URLSearchParams(window.location.search).get('create') === 'true') {
      navigate(workerUrl(result.id), result);
    }
  }

  function onDeleted(id) {
    setWorkers(ids => ids.filter(worker => worker !== id));
    attemptedProfiles.current.delete(id);
    if (new URLSearchParams(window.location.search).get('worker') === id) {
      navigate('/', { deleted: true });
    }
  }

  return <>
    <a className="skip-link" href="#worker-settings">К содержанию</a>
    <div className="dashboard" onClick={onLink}>
      <Sidebar workers={workers} selected={selected} creating={creating} status={listStatus} statuses={statuses} statusError={statusError} />
      <main id="worker-settings" tabIndex={-1} ref={main}>
        <div className="workspace">
          {selected ? /^\d+$/.test(selected) ? <WorkerPage key={selected} id={selected} attemptedProfiles={attemptedProfiles.current}
            status={statuses[selected]} onStatus={state => setStatuses(current => ({ ...current, [selected]: { state } }))} onDeleted={onDeleted}
            feedback={result?.id === selected ? 'Воркер создан.' : ''} />
            : <p className="form-error" role="status">Неверный ID воркера.</p>
            : creating ? <WorkerCreate onCreated={onCreated} workerUrl={workerUrl} /> : <Overview workers={workers} status={listStatus} statuses={statuses} deleted={result?.deleted} />}
        </div>
      </main>
    </div>
  </>;
}

function Sidebar({ workers, selected, creating, status, statuses, statusError }) {
  const [search, setSearch] = useState('');
  const query = search.trim().replace(/^#/, '');
  const visible = workers.filter(id => id.includes(query));
  return <aside className="sidebar" aria-label="Панель воркеров">
    <a className="brand" href="/" aria-label="Mailing bot — главная" data-panel-link>
      <span className="brand-mark" aria-hidden="true"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round"><rect x="3" y="5" width="18" height="14" rx="3"/><path d="m4 7 8 6 8-6"/></svg></span>
      <span>Mailing bot <small>Панель управления</small></span>
    </a>
    <nav className="worker-nav" aria-labelledby="workers-title">
      <h2 id="workers-title" className="section-label">Воркеры <span className="count">{workers.length}</span></h2>
      <label htmlFor="worker-search" className="sr-only">Поиск воркеров по ID</label>
      <div className="worker-tools">
        <div className="search-field">
          <svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round"><circle cx="10.5" cy="10.5" r="5.5"/><path d="m15 15 4 4"/></svg>
          <input id="worker-search" type="search" placeholder="Поиск по ID" aria-controls="worker-list" autoComplete="off" value={search} onChange={event => setSearch(event.target.value)} />
        </div>
        <a className="icon-button worker-add" href={createUrl} aria-current={creating ? 'page' : undefined} aria-label="Создать воркера" title="Создать воркера" data-panel-link>
          <svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round"><path d="M12 5v14M5 12h14"/></svg>
        </a>
      </div>
      <ul id="worker-list" className="worker-list">
        {visible.map(id => {
          const { color, label } = workerStatus(statuses[id]);
          return <li key={id}><a className="worker" href={workerUrl(id)} aria-current={selected === id ? 'page' : undefined} data-panel-link>
            <span className="worker-id">#{id}</span><span className={`worker-state worker-state--${color}`}>{label}</span>
          </a></li>;
        })}
      </ul>
      {!visible.length && <p className="worker-empty" role="status">{status || (workers.length ? 'По этому ID ничего не найдено.' : 'Нет импортированных аккаунтов.')}</p>}
    </nav>
    <p className="local-note"><span aria-hidden="true" /> {statusError ? 'Статусы не обновляются' : 'Локальная панель'}</p>
  </aside>;
}

function Overview({ workers, status, statuses, deleted }) {
  return <>
    <header className="page-header">
      <p className="eyebrow">Рабочая область</p>
      <div className="page-title"><h1>Обзор воркеров</h1><a className="button" href={createUrl} data-panel-link>Создать воркера</a></div>
      <p>Выбери аккаунт, чтобы настроить получателя и текст сообщения.</p>
    </header>
    {deleted && <p className="feedback overview-notice" role="status">Воркер удалён.</p>}
    <section className="surface overview" aria-labelledby="overview-title">
      <header className="section-header">
        <div><h2 id="overview-title">Карта воркеров</h2><p>{status || (workers.length ? 'Каждая цветная ячейка — аккаунт Telegram.' : 'Пока нет аккаунтов. Для начала импортируй папку tdata.')}</p></div>
        <span className="overview-count">Всего: <strong>{workers.length}</strong></span>
      </header>
      <ul className="worker-grid" aria-labelledby="overview-title">
        {workers.map(id => {
          const { color, label } = workerStatus(statuses[id]);
          return <li key={id}><a className={`worker-tile worker-tile--${color}`} href={workerUrl(id)} aria-label={`Воркер #${id}: ${label}`} title={`Воркер #${id} · ${label}`} data-panel-link /></li>;
        })}
        {Array.from({ length: Math.max(0, 10 - workers.length) }, (_, index) => <li className="worker-slot" aria-hidden="true" key={`slot-${index}`} />)}
      </ul>
      <ul className="legend" aria-label="Статусы воркеров">
        <li className="worker-state worker-state--active">В работе</li>
        <li className="worker-state worker-state--idle">В простое</li>
        <li className="worker-state worker-state--off">Выключен / ошибка</li>
        <li className="worker-state worker-state--empty">Свободная ячейка</li>
      </ul>
    </section>
    <p className="runtime-note">Запуск и остановка доступны в карточке воркера.</p>
  </>;
}

createRoot(document.getElementById('root')).render(<App />);
