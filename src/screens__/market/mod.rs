pub mod data; // reads only this screen uses

use dioxus::prelude::*;


#[component]
pub fn MarketScreen() -> Element{
    rsx!{

        p { class: "p-4", "Market" }
    }
}
