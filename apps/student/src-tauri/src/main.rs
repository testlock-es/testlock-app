// Oculta la consola en Windows en compilaciones de release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    testlock_student_lib::run()
}
