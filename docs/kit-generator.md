# Kit Generator

Draws drum kits at random from the one-shots on the card, plays them, and saves the one you like as a drum set.

![Kit Generator](images/kit-generator.png)

## Drawing kits

- **Drums** mode: each of the 8 pads draws from a role (kick, snare, clap, rim, closed hat, open hat, tom, cymbal,
  percussion), found from the file's name and folders. Change a pad's role as you like.
- **Chaos** mode: any one-shot, anywhere.
- Pick the folders to draw from: your samples (`User`), the factory library (`Elektron`), or both.

**Roll** draws 1 to 12 kits at once. Lock a pad to keep it through the next rolls; the dice redraw one kit or one pad.

Loops, samples of multi-samples, wavetables and long files are left out.

## Playing

The kit shown plays from Q S D F G H J K (A S D F… on QWERTY), a click on a pad, or C4 to C5 on a MIDI keyboard.
← → switch kits; the new kit plays at once.

**Replace** a pad: a list of the one-shots of its role (or all of them), searchable. Each file highlighted plays on
the pad at once; Enter or a double click keeps it, Esc puts the previous one back.

## Saving

**Save** writes the kit as a drum set: `User/Drum Sets/<Name>/<Name>.eldrum` and a copy of each sample, ready to load
on the Tonverk.
