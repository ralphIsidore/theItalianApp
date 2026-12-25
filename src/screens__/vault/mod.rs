pub mod data; // reads only this screen uses

use dioxus::prelude::*;


#[component]
pub fn VaultScreen() -> Element{
    rsx!{

        p { class: "p-4", "Vault" }
    }
}