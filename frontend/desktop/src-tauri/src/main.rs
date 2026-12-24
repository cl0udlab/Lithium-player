// 發行版不要跳出主控台視窗
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    lithium_desktop_lib::run()
}
