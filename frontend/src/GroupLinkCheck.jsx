import React, { useState } from 'react';
import { api } from './api.js';

export function ChatField({ id, value, onChange, onGroupStatus, busy, onBusy }) {
  const [result, setResult] = useState(null);
  const [error, setError] = useState('');
  const [checking, setChecking] = useState(false);
  const isLink = /^(?:https?:\/\/)?(?:t\.me|telegram\.me)\//i.test(value.trim());

  async function check(join = false) {
    if (!isLink || busy || checking) return;
    if (join && !window.confirm(`Вступить в «${result.title}» от имени воркера #${id}?`)) return;
    setChecking(true);
    onBusy(true);
    setResult(null);
    setError('');
    try {
      const { access, status } = await api(`/workers/${id}/group-link`, {
        method: 'POST', body: new URLSearchParams({ link: value.trim(), join }),
      });
      setResult(access);
      setError(status.error || '');
      onGroupStatus(status);
      if (access?.state === 'member') onChange(access.chat_id);
    } catch (error) {
      setError(error.message);
    } finally {
      setChecking(false);
      onBusy(false);
    }
  }

  return <div className="field chat-field">
    <label htmlFor="group-id">ID чата Telegram</label>
    <div className="chat-controls">
      <input id="group-id" name="group_id" value={value} onChange={event => {
        onChange(event.target.value);
        setResult(null);
        setError('');
      }} placeholder="ID или ссылка t.me/…" maxLength={512} disabled={busy || checking} aria-describedby="group-hint group-link-status"
        onKeyDown={event => { if (event.key === 'Enter' && isLink) { event.preventDefault(); void check(); } }} />
      {isLink && <button className="button quiet" type="button" disabled={busy || checking} onClick={() => check()}>Проверить ссылку</button>}
    </div>
    <small id="group-hint">Если воркер ещё не в группе, вставь ссылку t.me и нажми «Проверить ссылку». ID подходит для чата, который уже есть в диалогах воркера. Свой ID — «Избранное». Пустое поле снимает привязку.</small>
    <p id="group-link-status" role="status" className={error ? 'form-error' : 'feedback'}>
      {checking ? 'Проверяем через Telegram…' : error || (result?.state === 'member' ? `${result.title} · ID ${result.chat_id}. Сохрани настройки, чтобы привязать чат.`
        : result?.state === 'can_join' ? `${result.title} — ${result.approval_required ? 'нужно одобрение администратора.' : 'Telegram принимает ссылку, можно попробовать вступить.'}`
        : result?.state === 'pending' ? 'Заявка отправлена. Проверь ссылку снова после одобрения.' : '')}
    </p>
    {result?.state === 'can_join' && <button className="button quiet" type="button" disabled={busy || checking} onClick={() => check(true)}>{result.approval_required ? 'Подать заявку' : 'Вступить'}</button>}
  </div>;
}
