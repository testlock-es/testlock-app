import { Button, Card, Icon } from "./ui";

export function AgentMissing({ message, onRetry }: { message: string; onRetry: () => void }) {
  return (
    <Card className="missing enter">
      <span className="icon-tile"><Icon name="alert" /></span>
      <h1>Falta el servicio de TestLock</h1>
      <p className="lead">{message || "La app no encuentra el servicio que aplica las reglas del examen."}</p>
      <ol className="steps">
        <li>Comprueba que has instalado TestLock con el instalador oficial.</li>
        <li>Reinicia el equipo para que el servicio arranque.</li>
        <li>Si sigue fallando, avisa a tu profesor antes del examen.</li>
      </ol>
      <Button onClick={onRetry} block icon="refresh">Reintentar</Button>
    </Card>
  );
}