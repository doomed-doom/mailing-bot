import React, { useEffect, useState } from 'react';
import { api } from './api.js';

const dateFormat = new Intl.DateTimeFormat('ru', { dateStyle: 'medium', timeStyle: 'medium' });

export function DeliveryLog({ id, revision }) {
  const [before, setBefore] = useState(null);
  const [page, setPage] = useState(null);
  const [error, setError] = useState('');

  useEffect(() => {
    const controller = new AbortController();
    let timer;
    async function load() {
      try {
        const path = `/workers/${id}/logs${before ? `?before=${before}` : ''}`;
        const data = await api(path, { signal: controller.signal });
        if (!controller.signal.aborted) {
          setPage({ ...data, before });
          setError('');
        }
      } catch (error) {
        if (!controller.signal.aborted) setError(error.message);
      } finally {
        if (!before && !controller.signal.aborted) timer = setTimeout(load, 5000);
      }
    }
    void load();
    return () => { controller.abort(); clearTimeout(timer); };
  }, [id, before, revision]);

  const current = page?.before === before ? page : null;
  return <section className="surface delivery-log" aria-labelledby="delivery-log-title">
    <header className="section-header">
      <div><h2 id="delivery-log-title">Журнал отправок</h2><p>Ручные отправки и отправки по расписанию.</p></div>
    </header>
    <div className="delivery-log-body">
      {error && <p className="form-error" role="status">{error}</p>}
      {!current && !error && <p className="runtime-note" role="status">Загружаем журнал…</p>}
      {current?.entries.length === 0 && <p className="runtime-note">Отправок пока не было.</p>}
      {current?.entries.length > 0 && <ol className="delivery-entries">
        {current.entries.map(entry => {
          const date = new Date(entry.started_at_ms);
          const failed = entry.error != null;
          const sent = entry.message_id != null;
          return <li key={entry.id}>
            <div className="delivery-heading">
              <span className={`worker-state worker-state--${failed ? 'off' : sent ? 'active' : 'idle'}`}>
                {failed ? 'Ошибка' : sent ? 'Отправлено' : 'Без подтверждения'}
              </span>
              <time dateTime={date.toISOString()}>{dateFormat.format(date)}</time>
            </div>
            <p className="delivery-meta">{entry.scheduled ? 'По расписанию' : 'Вручную'} · Чат <span className="worker-id">{entry.chat_id}</span>{sent && ` · ID сообщения: ${entry.message_id}`}</p>
            {failed && <p className="form-error">{entry.error}</p>}
          </li>;
        })}
      </ol>}
      {(before || current?.next_before) && <footer className="delivery-nav">
        {before && <button className="button quiet" type="button" onClick={() => setBefore(null)}>К последним</button>}
        {current?.next_before && <button className="button quiet" type="button" onClick={() => setBefore(current.next_before)}>Более ранние</button>}
      </footer>}
    </div>
  </section>;
}
