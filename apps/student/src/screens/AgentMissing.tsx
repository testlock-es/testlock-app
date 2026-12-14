import { Button, Card } from "./ui";

export function AgentMissing({ message, onRetry }: { message: string; onRetry: () => void }) {
  return (
    <Card>
      <h1>Falta el servicio de TestLock</h1>
      <p className="muted">{message}</p>
      <ol className="steps">
        <li>Comprueba que has instalado TestLock con el instalador oficial.</li>
        <li>Reinicia el equipo para que el servicio arranque.</li>
        <li>Si sigue fallando, avisa a tu profesor antes del examen.</li>
      </ol>
      <Button onClick={onRetry}>Reintentar</Button>
    </Card>
  );
}
