# Preview

Plays a multi-sample through ready-made note sequences, to hear it in context and compare instruments on the same
notes.

![Preview](images/preview.png)

1. Pick a folder of multi-samples (the card's `User/Multi-sampled Instruments` by default) and a multi-sample.
2. Pick a sequence: **keys**, **bass**, **pads**, **chromatic** or **velocity ramp**. The notes appear as a piano
   roll, folded into the multi-sample's range.
3. Play. Switch multi-sample or sequence while it plays: the new one continues at the same position, so two sounds are
   compared on the same notes.

**Export** saves what plays as a WAV file.

The sequences are rendered by Tontools, not by the Tonverk. The way the device picks a key zone and a velocity layer
is not documented by Elektron: Preview follows what is most likely (nearest key zone, the layer whose threshold the
velocity reaches), and effects, filter and envelopes of the Tonverk are not heard.
