// Eventos del modo demo: un pequeño bus en memoria para que los simuladores puedan avisar a la página.
type Handler = (e: { event: string; payload: unknown }) => void;
const handlers = new Map<string, Set<Handler>>();

export async function listen(event: string, cb: Handler) {
  if (!handlers.has(event)) handlers.set(event, new Set());
  handlers.get(event)!.add(cb);
  return () => { handlers.get(event)?.delete(cb); };
}

export function emit(event: string, payload?: unknown) {
  handlers.get(event)?.forEach((cb) => cb({ event, payload }));
}
