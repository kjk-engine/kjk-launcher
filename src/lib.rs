//! kjk-launcher: keeps installed versions of kjk side by side, checks
//! GitHub for a newer release when it starts, and installs one only when
//! the player asks. Saves and settings stay in kjk's own folder; the
//! launcher backs them up before a version starts for the first time.

pub mod activity;
pub mod adding;
pub mod args;
pub mod backup;
pub mod cli;
pub mod command;
pub mod config;
pub mod couch;
pub mod folders;
pub mod game_setup;
pub mod github;
pub mod guides;
pub mod helper;
pub mod install;
pub mod kept;
pub mod kjk_report;
pub mod kjk_settings;
pub mod launch;
pub mod lighting;
pub(crate) mod lock;
pub mod log;
pub mod mod_answers;
pub mod mod_list;
pub mod my_mods;
pub mod notes;
pub mod own;
pub mod pad;
pub mod patch;
pub(crate) mod place;
pub mod run;
pub mod running;
pub mod selfupdate;
pub mod service;
pub mod shim;
pub mod shot;
pub mod size;
pub mod studio;
pub mod studio_run;
pub mod theme;
pub mod this_launcher;
pub mod ui;
pub(crate) mod unpack;
pub mod versions;
pub mod widgets;
