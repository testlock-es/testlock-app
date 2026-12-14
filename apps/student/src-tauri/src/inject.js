// Se inyecta en cada página del navegador de examen (PoliformaT).
// Detecta entregas (tests y tareas) y calcula el SHA-256 de los archivos que el alumno adjunta.
(function () {
  if (window.__testlockInjected) return;
  window.__testlockInjected = true;
  const CFG = __TESTLOCK_CFG__;
  const KEY = "testlock_selected_files";

  function invoke(kind, payload) {
    try {
      window.__TAURI_INTERNALS__.invoke("exam_report", { kind: kind, payload: payload });
    } catch (e) {
      /* fuera de TestLock */
    }
  }

  function remembered() {
    try {
      return JSON.parse(sessionStorage.getItem(KEY) || "[]");
    } catch (e) {
      return [];
    }
  }

  async function sha256(file) {
    if (file.size > 200 * 1024 * 1024) return null;
    const buf = await file.arrayBuffer();
    const digest = await crypto.subtle.digest("SHA-256", buf);
    return Array.from(new Uint8Array(digest)).map((b) => b.toString(16).padStart(2, "0")).join("");
  }

  // Archivos elegidos: se guardan en sessionStorage porque en Sakai el adjunto y el envío
  // pueden estar en páginas distintas.
  document.addEventListener(
    "change",
    async function (e) {
      const el = e.target;
      if (!(el instanceof HTMLInputElement) || el.type !== "file") return;
      if (CFG.sel.file_inputs && !el.matches(CFG.sel.file_inputs)) return;
      const list = remembered();
      for (const f of Array.from(el.files || [])) {
        list.push({ name: f.name, size: f.size, sha256: await sha256(f) });
      }
      sessionStorage.setItem(KEY, JSON.stringify(list.slice(-20)));
    },
    true,
  );

  function tool() {
    const u = location.href.toLowerCase();
    if (u.includes("samigo")) return "test";
    if (u.includes("assignment")) return "assignment";
    return "other";
  }

  document.addEventListener(
    "click",
    function (e) {
      const target = e.target instanceof Element ? e.target : null;
      if (!target || !CFG.sel.submit_buttons.length) return;
      const btn = target.closest(CFG.sel.submit_buttons.join(","));
      if (!btn) return;
      const onExamPage = CFG.sel.url_patterns.length === 0 || CFG.sel.url_patterns.some((p) => location.href.includes(p));
      if (!onExamPage) return;
      invoke("submission", {
        tool: tool(),
        url: location.href,
        button: btn.id || btn.getAttribute("name") || btn.textContent.trim().slice(0, 60),
        files: remembered(),
      });
      sessionStorage.removeItem(KEY);
    },
    true,
  );

  if (!CFG.allow_clipboard) {
    ["copy", "cut", "paste"].forEach(function (ev) {
      document.addEventListener(ev, function (e) { e.preventDefault(); }, true);
    });
  }
  if (CFG.kiosk) {
    document.addEventListener("contextmenu", function (e) { e.preventDefault(); }, true);
  }
})();
