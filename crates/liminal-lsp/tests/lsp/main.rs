//! The language server in process, through scripted sessions: one or more
//! for each feature, and the hard cases (rapid edits, a large file, a file
//! that is not UTF-8, a file deleted while open, requests while loading).

mod cites;
mod code;
mod commands;
mod diagnostics;
mod editing;
mod harness;
mod languages;
mod lifecycle;
mod navigation;
mod stress;
