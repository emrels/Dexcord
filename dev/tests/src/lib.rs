//! Integration and unit tests for Dexcord product crates.
//!
//! Tests live here (never in product crates). Each module
//! targets one crate's public API.

#[cfg(test)]
mod api;
#[cfg(test)]
mod capability;
#[cfg(test)]
mod config;
#[cfg(test)]
mod consent;
#[cfg(test)]
mod data_dir;
#[cfg(test)]
mod dexcli_launch;
#[cfg(test)]
mod dexcli_plugin_check;
mod dexcli_plugin_info;
mod dexcli_plugins;
#[cfg(test)]
mod dexcli_setup;
#[cfg(test)]
mod dexcli_updates;
#[cfg(test)]
mod dexcore;
#[cfg(test)]
mod dexnative_about;
#[cfg(test)]
mod dexnative_aura;
#[cfg(test)]
mod dexnative_composer;
#[cfg(test)]
mod dexnative_consent;
#[cfg(test)]
mod dexnative_frame;
#[cfg(test)]
mod dexnative_gate;
#[cfg(test)]
mod dexnative_menu;
#[cfg(test)]
mod dexnative_motion;
#[cfg(test)]
mod dexnative_rules;
#[cfg(test)]
mod directory;
#[cfg(test)]
mod directory_proxy;

#[cfg(test)]
mod dexnative_popup;
#[cfg(test)]
mod dexnative_scale;
#[cfg(test)]
mod dexnative_settings;
#[cfg(test)]
mod dexnative_slots;
#[cfg(test)]
mod dexnative_sound;
#[cfg(test)]
mod dexnative_theme;
#[cfg(test)]
mod dexnative_titlebar;
#[cfg(test)]
mod dexplugin_runtime;
#[cfg(test)]
mod dexproxy;
#[cfg(test)]
mod dexproxy_ca;
#[cfg(test)]
mod error;
#[cfg(test)]
mod gateway_test_plugin;
#[cfg(test)]
mod install_record;
#[cfg(test)]
mod live_reload;
#[cfg(test)]
mod loader;
#[cfg(test)]
mod manifest;
#[cfg(test)]
mod message_editor_plugin;
#[cfg(test)]
mod no_analytics_plugin;
#[cfg(test)]
mod permission;
#[cfg(test)]
mod plugin_archive;
#[cfg(test)]
mod plugin_budget;
#[cfg(test)]
mod plugin_download;
#[cfg(test)]
mod plugin_identity;
#[cfg(test)]
mod plugin_order;
#[cfg(test)]
mod plugin_package;
#[cfg(test)]
mod plugin_panels;
#[cfg(test)]
mod plugin_privacy;
#[cfg(test)]
mod plugin_signature;
#[cfg(test)]
mod plugin_update;
#[cfg(test)]
mod script_block;
#[cfg(test)]
mod script_notices;
#[cfg(test)]
mod script_plugins;
#[cfg(test)]
mod script_presence;
#[cfg(test)]
mod script_stop;
#[cfg(test)]
mod script_timers;
#[cfg(test)]
mod setting_fields;
#[cfg(test)]
mod settings;
