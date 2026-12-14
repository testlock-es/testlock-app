# TestLock · App del alumno

La aplicación que el alumnado instala para hacer exámenes con su portátil en la
**Universitat Politècnica de València** (PoliformaT). Es software libre para que cualquiera pueda
comprobar qué hace en el ordenador del alumno y, sobre todo, qué **no** hace.

- El alumno escribe su nombre y el código del examen; no necesita cuenta.
- Durante el examen solo puede acceder a las webs y aplicaciones que permite el profesor.
- La actividad (webs, aplicaciones, archivos, entregas) queda registrada con fecha y hora, encadenada
  con hashes para que no se pueda alterar, y se envía al servidor del examen.
- Al terminar, el ordenador vuelve a la normalidad automáticamente.

El panel del profesorado y el servidor son un servicio aparte y no forman parte de este repositorio.

## Estructura

| Carpeta | Qué es |
|---|---|
| `apps/student` | Interfaz del alumno (Tauri 2 + React) |
| `crates/testlock-agent` | Servicio del sistema: bloqueo de red (WFP, pf, nftables), DNS, apps, archivos |
| `crates/testlock-core` | Núcleo: cadena de eventos, configuración firmada, diario local, justificantes |
| `packaging/` | Instalación del servicio en Windows, macOS y Linux |
| `scripts/prepare-sidecar.mjs` | Copia el agente compilado junto a la app para empaquetarlo |

## Qué se registra y qué no

- **Sí**: webs visitadas o bloqueadas, aplicaciones abiertas y cerradas, archivos abiertos de la
  carpeta del examen, cambios de ventana, número de pantallas y de escritorios virtuales, entregas.
- **No**: capturas de pantalla, cámara, micrófono, teclas pulsadas, contenido de archivos ni nada fuera
  del horario del examen. Los archivos solo se identifican por su huella SHA-256.

## Desarrollo

```bash
cargo test --workspace                          # núcleo y agente
sudo -E cargo run -p testlock-agent -- run      # agente (necesita privilegios)
node scripts/prepare-sidecar.mjs                # agente junto a la app
(cd apps/student && npm ci && npx tauri dev)    # app del alumno
```

La app necesita `VITE_SUPABASE_URL` y `VITE_SUPABASE_ANON_KEY` del servidor del examen, y el agente
la clave pública con la que el servidor firma las configuraciones.

## Seguridad, en corto

- La configuración del examen la firma el servidor (Ed25519) y el agente solo acepta firmas con la
  clave pública compilada en él.
- Cada evento lleva el hash del anterior; el servidor rechaza huecos o alteraciones.
- Si se corta internet, el agente guarda todo en local y lo envía al volver.
- Si el agente se cae, el bloqueo de red se libera solo en Windows (sesión WFP dinámica); en macOS y
  Linux lo retoma al reiniciar, y `testlock-agent unlock` lo quita a mano.
- Límites conocidos: ver [docs/LIMITACIONES.md](docs/LIMITACIONES.md).

## Licencia

Software libre bajo la licencia **GNU AGPL v3 o posterior** ([LICENSE](LICENSE)).
Para avisar de un fallo de seguridad, lee [SECURITY.md](SECURITY.md).
