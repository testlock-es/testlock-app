// Modo demo: la ventana del navegador no se puede minimizar ni cerrar; los botones no hacen nada.
const noop = async () => {};
export function getCurrentWindow() {
  return { close: noop, minimize: noop, toggleMaximize: noop, isMaximized: async () => false, onResized: async () => () => {} };
}