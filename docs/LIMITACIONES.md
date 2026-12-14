# Límites conocidos de la v1

TestLock reduce mucho las trampas fáciles y deja rastro de las difíciles, pero no es infalible. Esto es lo que conviene saber.

1. **Un alumno con control total de su ordenador** (administrador, máquina virtual, segundo dispositivo) puede intentar engañar al agente. Lo mitigamos con: detección de máquinas virtuales, cadena de hashes, alertas por equipos compartidos o varios equipos, y el cruce de entregas con PoliformaT. Un móvil al lado no se puede detectar: sigue haciendo falta vigilancia presencial.
2. **Eventos de entrega desde la interfaz**: la app del alumno informa de los clics en «Enviar» de PoliformaT. Un alumno muy hábil podría fabricar ese evento; por eso el panel cruza la hora y la huella del archivo con la exportación de PoliformaT.
3. **Modo quiosco**: la ventana del examen va a pantalla completa y siempre encima, pero el sistema no deja bloquear Alt+Tab ni Cmd+Tab. Cada salida de la ventana queda registrada y, si son muchas, genera alerta.
4. **Apple Intelligence y funciones de IA del sistema** (Copilot de Windows, etc.): en la v1 se bloquean sus dominios de red, pero no se detecta su uso local.
5. **Red por aplicación**: en la v1 la lista de webs permitidas vale para todo el ordenador, no por app.
6. **macOS**: el código del cortafuegos (pf) y del servicio no se ha probado aún en un Mac real; la CI de GitHub lo compilará y probará.
7. **Selectores de PoliformaT**: los botones de envío y campos de archivo de PoliformaT están configurados según su HTML conocido. Hay que validarlos con una cuenta real de la UPV antes del primer examen.
8. **Alumnos sin cuenta**: el alumno escribe su nombre, así que nadie verifica que sea quien dice ser. TestLock avisa si un mismo nombre aparece en varios equipos o un equipo con varios nombres, y el cruce con PoliformaT (que sí exige cuenta UPV) delata entregas hechas por otra persona. Comprobar la identidad en el aula sigue siendo cosa del profesor. Más adelante se puede añadir el acceso con la cuenta de la universidad.
9. **Safe Exam Browser**: la UPV ya ofrece SEB para «Exámenes» de PoliformaT. TestLock lo complementa (red de todo el equipo, apps, archivos, entregas y exámenes en papel), no lo sustituye.
