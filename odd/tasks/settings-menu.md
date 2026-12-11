# Settings menu (pre-beta)

An in-game settings menu in the player, opened while playing, with the game paused underneath.
Branches: one per task, squash-merged to `main` in order. Tests: `cargo test` (RED first).

## Specs

- S1. User: "se puede hacer que sea en caliente? me refiero mientras se esta jugando sacar el menu segun que
  combinacion de botones." The menu opens over the running game with F1 or Start + Select (keyboard: Enter + Right
  Shift), and the game is paused while it is open.
- S2. User: "podriamos dejarla como una prebeta". The menu says it is a pre-beta.
- S3. User: "resolucion, fps, volumen de audio, etc..." Volume, full screen and resolution can be changed and apply
  at once. FPS is left out of this version (agreed: it may speed the whole game up; needs investigation).
- S4. User: "poder hacer la seleccion de texturas mejoradas (ahora mismo solo tenemos el de las fuentes, pero más
  adelante tal vez podriamos mejorar algunas del juego)". Enhanced text on or off, applied while playing.
- S5. User: "Seleccion de idioma (gracias por ejemplo al parche que tenemos de castellano, o si añadimos algun otro)".
  English or Spanish; saved and applied at the next start. The patch is applied on the user's machine from the user's
  copy; no game or patch data enters the repository.
- S6. The choices are remembered between runs.
- S7. User: "más adelante se puede hacer el menu parecido a los que tiene el juego?" What the menu does is kept apart
  from how it looks, so the look can be replaced later. (The game-like look itself is not part of this version.)

## Tasks

- [x] T1 (S1, S2, S3 volume and full screen, S6, S7) menu, pause, overlay, saved settings. Inline. PR #134; the
  user tried it in game ("perfecto", 2026-12-11).
- [ ] T2 (S3 resolution, S4) resolution and enhanced text while playing. Inline. Tests pass; in game is for the
  user to check.
- [ ] T3 (S5) language. Inline. Tests pass; the game starts in Spanish from the saved setting; the installer makes
  the same file as `xdelta3` by hand and refuses another file. Fixed on the way: the enhanced text broke the
  translation's accents (postmortem 026).
- T4 (restart prompt, L: "si cambiamos el idioma y le da a continuar, seria reiniciar el juego para aplicar el cambio"): leaving the menu after a language change asks whether to restart now; "Later" is the marked answer and the prompt warns that unsaved progress is lost. Inline. Done: menu, overlay and window tests; restart observed in game.

## Log

- L1 (2026-12-11) "perfecto, nos quedaria implementar un premenu poder hacer la seleccion de texturas mejoradas (ahora
  mismo solo tenemos el de las fuentes, pero más adelante tal vez podriamos mejorar algunas del juego). Seleccion de
  idioma (gracias por ejemplo al parche que tenemos de castellano, o si añadimos algun otro). resolucion, fps, volumen
  de audio, etc..."
- L2 (2026-12-11) The user asked for it in-game ("en caliente") and as a pre-beta; asked about a game-like look later;
  approved with "dale".
- L3 (2026-12-11) Verified: the Spanish patch (Muramasa Team, v0.98) is an xdelta over the 1.06 `NinPriPatch.cpk`;
  `xdelta3` applies it cleanly and the source MD5 is the one the patch declares. Not yet seen in game.
- L4 (2026-12-11) The player has keyboard input only; game controllers are not part of this feature.
