// Yayın derlemesinde konsol penceresi açılmaz
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    karva_studio_lib::run()
}
