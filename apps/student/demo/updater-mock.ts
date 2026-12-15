// Modo demo: ?update=1 simula que hay una versión nueva.
export async function check() {
  if (!new URLSearchParams(location.search).has("update")) return null;
  return {
    version: "0.2.1",
    async downloadAndInstall(cb: (ev: { event: string; data: { contentLength?: number; chunkLength: number } }) => void) {
      cb({ event: "Started", data: { contentLength: 100, chunkLength: 0 } });
      for (let i = 0; i < 10; i++) {
        await new Promise((r) => setTimeout(r, 250));
        cb({ event: "Progress", data: { chunkLength: 10 } });
      }
      cb({ event: "Finished", data: { chunkLength: 0 } });
    },
  };
}