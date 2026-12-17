//! Getting the user's own game ready to play. The program that does it (the launcher) shows the steps; the work is
//! here, apart from any window: decrypting the game as it comes off the console with the user's own tool, moving it into
//! the application, and installing the Spanish translation.
pub mod decrypt;
pub mod moving;
pub mod texpack;
pub mod translation;
pub mod update;
