export async function api(path, options) {
  const response = await fetch(`/api${path}`, options);
  if (!response.ok) throw new Error(await response.text() || 'Запрос не выполнен.');
  if (response.status !== 204) return response.json();
}
