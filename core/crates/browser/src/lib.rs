//! The browser column's rules, apart from any web view (Swift's
//! `Sources/Overterm/Browser`, its pure parts): each answers as the Swift
//! app's does (`Tests/Answers/browser`). The view itself — WebKit,
//! WebView2, WebKitGTK — is the desktop's.

pub mod access;
pub mod actions;
pub mod agent;
pub mod agent_data;
pub mod agent_hosts;
pub mod device;
pub mod downloads;
pub mod driving;
pub mod extension_sites;
pub mod history;
pub mod history_store;
pub mod links;
pub mod network;
pub mod permissions;
pub mod profiles;
pub mod screenshot;
pub mod servers;
pub mod shields;
pub mod start;
pub mod status_line;
pub mod tab_row;
pub mod toolbar;
pub mod tools;
pub mod url;
