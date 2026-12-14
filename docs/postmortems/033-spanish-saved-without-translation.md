# 033: the menu said Spanish while the game ran in English

## Symptom

With Spanish saved and the translation later removed (or its folder moved), the game started in English but the
settings menu still showed Spanish as the language, and offered to switch to English as if the game were in Spanish.

## Cause

At start the player worked out which language it would run (`running`: English when the translation file was missing)
but left the settings it showed the menu with unchanged, so the menu read the saved Spanish.

## Fix

`menu::language_in_use(saved, translation_installed)` decides the language of the run and the session's settings take
it, so the menu shows what runs. The saved settings are not touched: a change of another setting made meanwhile keeps
the saved Spanish (`take_changes` copies only what changed), and the choice comes back when the translation does.
Both are pinned by tests.

## Lesson

A value derived at start (what actually runs) must replace the stored one everywhere it is read, not only where it is
used first; and say in a test which of the two, stored or in use, is saved.
