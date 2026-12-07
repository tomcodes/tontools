# Convert to 48 kHz

The Tonverk works at 48 kHz. This tool resamples, in place, the WAV files of the card that are not at 48 kHz **and that
nothing uses**: no project, multi-sample or preset. Those would change if their samples did (their loop and trim points
count samples), so they are never touched.

![Convert to 48 kHz](images/convert-48k.png)

Left out and listed: files something uses, files in a `Wavetables` folder, files that cannot be read. The conversion is
refused while a project, multi-sample or preset cannot be read (Tontools could not be sure a file is unused), on a
write-protected card, or without enough room.

How it runs, so the card is never left half converted:

1. Every file is converted into a work folder on the card; the originals are untouched.
2. Every copy is read back and checked.
3. Each original is swapped with its copy.
4. The work folder is deleted.

Cancel works until the swap starts. Channels, bit depth and the file's metadata (loop points, tempo…) are kept, with
positions rescaled to 48 kHz.
