# 020 The sound cut at every other scene change: the pacer never refilled the queue (this PR)

## Symptom
Loading a save and walking into the next scene cut the sound for a moment. Going back and forth again, one change
was clean and the following one cut, over and over.

## Cause
The player holds each audio port's queue about 100 ms ahead of the device (`audio::LEAD`). A scene change stalls the
emulator for 50 to 60 ms; the device plays on, so the queue falls to about 40 ms. Only a game that then runs faster
than real time for those 60 ms fills the queue again, and the pacer forgave any lag over 50 ms instead
(`MAX_LAG_US`). The queue stayed short, the next stall emptied it (an audible cut), and the restart waited for a full
lead again: hence every other time.

## Detection
A temporary probe printed, twice a second, the wall time, the game time, the sound produced and the queue's level.
The level showed a sawtooth (about 90 ms, a stall, about 35 ms, a cut, about 90 ms), and the game clock fell behind
the wall clock in steps of about 50 ms, 1.46 s in 92 s. A first probe of long intervals between hand-overs found
nothing: no single stall was long enough to empty a full queue.

## Fix
`MAX_LAG_US` is the queue's lead: a stall the queue can cover is caught up, which fills the queue again. In the same
scripted 95 s session the gaps went from 1452 ms to 172 ms and the lag from 1460 ms to 80 ms. The two gaps left come
from stalls longer than the lead.

## Test
`a_stall_the_sound_queue_covers_is_caught_up` pins that an 80 ms stall is made up without sleeping; it fails with
the old bound.

## Lesson
A buffer absorbs a delay only if something refills it afterwards.
