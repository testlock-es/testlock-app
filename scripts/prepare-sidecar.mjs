#!/usr/bin/env node
// Compila el agente en modo release y lo copia como «sidecar» de la app Tauri:
//   apps/student/src-tauri/binaries/testlock-agent-<target>[.exe]
// Uso: node scripts/prepare-sidecar.mjs [target]   (por defecto, el del host)
// Requiere TESTLOCK_PUBLIC_KEY en el entorno para builds de producción.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const host = execFileSync("rustc", ["-vV"], { encoding: "utf8" }).match(/host: (\S+)/)[1];
const target = process.argv[2] ?? host;
if (!process.env.TESTLOCK_PUBLIC_KEY) console.warn("AVISO: TESTLOCK_PUBLIC_KEY no definida; el agente no aceptará configuraciones en release.");
execFileSync("cargo", ["build", "--release", "-p", "testlock-agent", "--target", target], { cwd: root, stdio: "inherit" });
const ext = target.includes("windows") ? ".exe" : "";
const out = join(root, "apps/student/src-tauri/binaries");
mkdirSync(out, { recursive: true });
copyFileSync(join(root, "target", target, "release", `testlock-agent${ext}`), join(out, `testlock-agent-${target}${ext}`));
console.log(`sidecar listo: binaries/testlock-agent-${target}${ext}`);
