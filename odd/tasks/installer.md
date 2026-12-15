# Installer and first run

Objective: a first-run installer inside the player that asks for the game, optionally installs the translation,
lets the user choose where the program is installed, and shows the Muramasa Mac logo when the game is launched.
Branch `feat/installer-*`, one pull request per task, delivery strategy `ask-on-risk`. Tests:
`cargo test -p player -p kernel -p render -p gpu`.

Engram mirror `odd/installer/tasks`: pending (the memory tool cannot tell the project apart in this workspace).

## Specs

- S1: "cuando se lanza el instalador tiene que pedir el juego"
- S2: "y como opcional le traduccion (de momento la de castellano, podriamos reflejar la pagina.)" The user confirmed
  that "reflejar la pagina" means showing the translation's page (answer: "2-si, me referia a eso", to showing the
  team's page with its credit and link).
- S3: without a translation the language cannot be changed and stays English ("me imagino que no permitimos
  modificar el idioma y se queda en ingles siempre, no?"). Checked in `menu.rs`: a fresh setting is so. Exception
  still open: if Spanish was saved and the translation is later removed, the game runs in English while the menu
  shows Spanish and lets the user change it to English; the installer's translation step has to deal with it.
- S4: the installer is a screen inside the player ("1-sip", to a screen inside the player, with the menu's own look).
- S5: "podriamos prepara para las dos cosas? si pasa la carpeta trabajaremos con ella": the folder of the game already
  decrypted, and the game as it comes off the console. Assumption: decrypting is not done yet; the second form is
  recognised and the screen says what is missing.
- S6: "lo ideal es que el eliga donde instalar nuestro programa"
- S7: "daremos la opcion de mover el juego dentro de la instalacion para que todo este junto y el dia de mañana si hay
  que borrar algo sea limpio e indoloro."
- S8: "(recordemos que las partidas salvadas deberian estar en otro lado)": saves outside the installation.
- S9: "para cuando se lanza el juego retocado hay 5 logos, quiero que utilices el primero de todos, es el que más me
  gusta." The first of the five "MURAMASA MAC" logos (top left) of `external-assets/muramasa-mac.jpeg`.

## Tasks

- T1 (S9): the logo, shown while the game loads. Inline. Done: tests for the picture and for when it is shown; the user is to see it in the game.
- T2 (S5, S6, S7, S8): what makes a game folder valid (`install.rs`, `player --check <folder>`), and `data_dir`, where saves stay outside every installation. Done. Assumption: add-on content is `addcont0/` in the game folder (the user's dump keeps it elsewhere: it reports none).
- T3a (S1, S4): the first-run screen: with no game chosen the window asks for it (folder dropped on it, or Enter for the system's dialog), shows what was found, keeps the choice in `game.txt` beside the settings and starts again. Done; the user is to try it. Choosing the place to install (S6) is T3b with T5.
- T4 (S2, S3): the translation step: the team's page, the patch applied to the user's own file. S3's open exception is closed (postmortem 033): the menu shows what runs and the saved Spanish is kept. The page and credit need the translators' address, which the user has not given and I do not guess; the patch step needs `xdelta3` and the user's own copy, as `scripts/install-spanish.sh` does. The user gave the page on 2026-12-14: https://tradusquare.es/proyectos/muramasa-rebirth/ (automated reads get HTTP 403, the user pasted the credits: romhacking Darkshadow3582, FluffyRacoon; translation FluffyRacoon, Darkshadow3582; proofreading Darkshadow3582; graphics Darkshadow3582, FluffyRacoon; the page names the team "Muramasa Team"). The script and README now point to it; the in-app patch step is done on branch feat/spanish-patch-step (translation.rs: zip LZMA + xdelta in pure Rust via the `zip` and `oxidelta` crates, checked byte for byte against `xdelta3` on the real 1.06 file; the first-run screen's T key; credit shown when installed).
- T5a (S6): `scripts/bundle.sh` builds `Muramasa Mac.app`; the player prefers the game inside the bundle. Done (#151); a rebuild keeps the game inside.
- T5b (S7): move the game into the app from the first-run screen (key M, only when the program is a bundle and the game is not already inside; copy, compare, put in place, then remove the original). Done; the user is to try it in the real app.
- T6 (S5): the game as it comes off the console (decrypted self files to the ELF the player reads). Done as an external tool the user configures
  (`MURAMASA_DECRYPT` / `decrypt.txt`); the player has no keys (see the 2026-12-14 decision in the Log).

## Log

- L1 (2026-12-11, user): "el siguiente step me imagino que es el instalador, hay que recordar que cuando se lanza el
  instalador tiene que pedir el juego, y como opcional le traduccion (de momento la de castellano, podriamos reflejar
  la pagina.) por cierto como manejamos cuando no hay traduccion, me imagino que no permitimos modificar el idioma y se
  queda en ingles siempre, no?"
- L2 (2026-12-11, user): "1-sip. 2-si, me referia a eso"
- L3 (2026-12-11, user): "podriamos prepara para las dos cosas? si pasa la carpeta trabajaremos con ella y lo ideal
  es que el eliga donde instalar nuestro programa y daremos la opcion de mover el juego dentro de la instalacion para
  que todo este junto y el dia de mañana si hay que borrar algo sea limpio e indoloro. (recordemos que las partidas
  salvadas deberian estar en otro lado) He adjuntado tambien un jpg con los logos para cuando se lanza el juego
  retocado hay 5 logos, quiero que utilices el primero de todos, es el que más me gusta."
- Today's game launch needs, from the user's own dump: `eboot.bin.elf` and the five module ELFs, the game's folder with
  `NinPri.cpk` (`app0`) and the update's `NinPriPatch.cpk`; `MURAMASA_APP0` is a list of folders, the one holding
  the update first and then the one holding the base game (both files in one folder also works). The add-on content
  (`MURAMASA_ADDCONT`) is optional: without it the player goes straight to the story. Nothing in the repository decrypts anything.
- 2026-12-14 user: "me gusta que al empezar se enseñe nuestro logo [...]" then wanted the first-run screen "más con el estilo del menu del juego" (done), the logo "en medio y luego que se desplazara hacia arriba" and the icon "en el icono de mac cuando se ejectua" (done, Dock only while running).
- 2026-12-14 evidence: the user's own game folder `/Volumes/Mac_Nvme/Games/Muramasa` is the console layout (`app/`, `patch/`, `addcont/`, `license/`), encrypted; now recognised (`Found::Console`). Decided with the user: T6 = one folder, ask once for what is missing (game licence, firmware), also accept PKG files (licence as zRIF or work.bin); decryption written clean-room from public format docs.
- 2026-12-14 decision (user, verbatim): "No quiero que las implementes en el instalador, eso seria ilegal. Utiliza la solucion del repo antiguo." T6 changes: the player carries no keys and no decryption. For the console layout it runs a decrypting tool the player configures (`MURAMASA_DECRYPT`, or the first line of `decrypt.txt` beside the settings) as `<tool> <console folder> <output folder>`, in a thread, and keeps the output (`~/.muramasa-rust/game`) only if it passes `install::inspect`. Same shape as the old study repo's `scripts/decrypt_addcont.sh`, whose tool stays on the user's machine. PKG input and firmware handling are dropped from the player.
- 2026-12-14 decision (user, verbatim): "tambien deberia incluir el app, la cosa debe funcionar a como cuando instalamos una aplicacion de mac, todo encapsulado de una carpeta. si se borra la carpeta se borrar todo". S6/S7 become: the installation is one Mac application bundle (`Muramasa Mac.app`) holding the program and, when the user chooses, the game (`Contents/Resources/game`); where it is installed is where the user puts the bundle. Deleting the bundle deletes the program and the game and nothing the player made (S8: saves, trophies and settings stay in `~/.muramasa-rust`). T5 is split: T5a builds the bundle and makes the player prefer the game inside it; T5b adds "move the game into the app" to the first-run screen (copy, check, then remove the original).
