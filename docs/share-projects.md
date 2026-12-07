# Share Projects

**Experimental**: the zips have been checked on a copy of a card, not yet by restoring one onto another Tonverk.

Makes a zip of a few projects and every sample, wavetable and multi-sample they use, laid out exactly as on the card.
Whoever receives it copies its content to the root of their card and opens the projects. Useful for lessons,
collaborations, or asking for help on a track. Nothing on your card changes.

![Share Projects](images/share-projects.png)

## Making the zip

1. Tick the projects to share. Each shows its size and how many files it uses.
2. Choose whether to **include the factory files** (off by default: every Tonverk has the factory library). They are
   listed in the zip's README either way. Include them when the other card may run an older firmware.
3. **Save the zip…** and pick where.

Warnings before you save:

- **Loaded on the Tonverk**: the latest changes of the project loaded on the device may only be in its working copy.
  Save the project on the Tonverk first, then put the card back.
- **Missing files**: they will be silent on the other card too. They are listed in the README.

A multi-sample is always shared whole: the project needs every sample of it, not only the notes your patterns play. To
make the zip smaller, load a [lighter copy](edit.md#lighter-copy) of a big multi-sample in the project first.

## Installing it

Copy everything in the zip to the root of the SD card (the folder that holds `Elektron` and `User`), keeping the
folders as they are, then open the projects on the Tonverk. Projects find their samples by their path on the card: do
not move or rename them. A project or a file with the same name already on the card is replaced.
