# Projects

Opens a Tonverk project and lists what it uses, without changing it.

- **Samples** and **wavetables**, with their pool slot as the Tonverk shows it (sample `038`, wavetable `W021`), their
  size, and whether they are on the card.
- **Multi-samples** loaded in the project, with the `.elmulti` or `.eldrum` they came from.
- **Played on**: the patterns and tracks that play each sound ("A02 track 5 (Single Player)").
- **Sounds the project no longer holds**: what a track plays by a number its table does not have, probably silent on
  the device.
- Creation and last save dates, size, patterns, firmware the project was saved with.

The project loaded on the Tonverk is marked. A project saved before firmware 1.5.0 is converted for good by 1.5.0 the
first time it opens it: [back it up](backup.md) first.

## Duplicate and rename

- **Duplicate** copies the project next to itself under a new name (its samples are shared, not copied).
- **Rename** renames its folder. The project loaded on the Tonverk cannot be renamed: the device remembers it by name.

The Tonverk's project format is not documented by Elektron. Tontools reads it from what the device writes (firmware
1.4 and 1.5), and says so when it meets something it does not know.
