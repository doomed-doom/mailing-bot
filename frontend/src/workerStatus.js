const states = {
  idle: { color: 'idle', label: 'В простое' },
  active: { color: 'active', label: 'В работе' },
  stopping: { color: 'active', label: 'Останавливается' },
  error: { color: 'off', label: 'Ошибка' },
  off: { color: 'off', label: 'Выключен' },
};

export const workerStatus = status => states[status?.state] ?? states.off;
