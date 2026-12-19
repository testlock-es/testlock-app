// Llamadas al servicio local de TestLock (a través de los comandos de Tauri).
import { invoke } from "@tauri-apps/api/core";

export type AgentState = "idle" | "active" | "finished";

export interface ExamConfig {
  exam_id: string;
  version: number;
  title: string;
  mode: "poliformat" | "paper";
  starts_at: string;
  ends_at: string;
  browser: { kiosk: boolean; start_url: string; allow_downloads: boolean; allow_clipboard?: boolean };
  files: { enforce: boolean; exam_folder_name: string };
  network: { allow_ai: boolean; allowed_domains?: string[]; allowed_ai_domains?: string[]; blocked_domains?: string[] };
  apps?: {
    mode: "allowlist" | "denylist";
    allowed: string[];
    forbidden: { name: string; kind: "ai" | "remote" | "recorder" | "vpn" | "teacher"; label: string | null }[];
    kill_forbidden: boolean;
  };
}

export interface AgentStatus {
  state: AgentState;
  session_id: string | null;
  student_name: string | null;
  exam_title: string | null;
  mode: string | null;
  starts_at: string | null;
  ends_at: string | null;
  config_version: number | null;
  online: boolean;
  pending_events: number;
  last_error: string | null;
  firewall: string;
  firewall_engaged: boolean;
  exam_folder: string | null;
  finish_reason: string | null;
  config: ExamConfig | null;
}

export interface Device {
  fingerprint: string;
  os: "windows" | "macos" | "linux";
  agent_version: string;
  info: Record<string, unknown>;
}

export interface InventoryItem {
  name: string;
  path: string;
  size: number;
  sha256: string | null;
}

export interface ReceiptFile {
  receipt_text: string;
  signature: string;
  key_id: string;
}

export const agent = {
  status: () => invoke<AgentStatus>("agent_status"),
  device: () => invoke<Device>("agent_device"),
  start: (args: Record<string, unknown>) => invoke<AgentStatus>("agent_start", { args }),
  inventory: () => invoke<InventoryItem[]>("agent_inventory"),
  receipt: (paths: string[]) => invoke<ReceiptFile>("agent_receipt", { paths }),
  log: () => invoke<Record<string, unknown>>("agent_log"),
  finish: () => invoke<AgentStatus>("agent_finish"),
  openBrowser: () => invoke<void>("open_exam_browser"),
  /** SOLO PARA PRUEBAS: el navegador del examen sin examen (se quitará en la versión definitiva). */
  openTestBrowser: () => invoke<void>("open_test_browser"),
  reloadBrowser: () => invoke<void>("reload_exam_browser"),
  saveText: (path: string, content: string) => invoke<void>("save_text_file", { path, content }),
  systemUser: () => invoke<{ user: string | null; home: string }>("system_user"),
};

export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  return (e as Error)?.message ?? "Error desconocido";
}
