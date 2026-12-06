use rodio::{OutputStream, Sink, buffer::SamplesBuffer};

const RATE: u32 = 16_000;
const BLOCK: usize = RATE as usize / 50;
const MAX_PENDING: usize = 15;

pub struct Playback {
    _stream: OutputStream,
    sink: Sink,
    pending: Vec<i16>,
}

impl Playback {
    pub fn open() -> Result<Self, Box<dyn std::error::Error>> {
        let (stream, handle) = OutputStream::try_default()?;
        let sink = Sink::try_new(&handle)?;
        sink.pause();
        Ok(Self {
            _stream: stream,
            sink,
            pending: Vec::with_capacity(BLOCK),
        })
    }

    pub fn push(&mut self, data: &[u8]) {
        self.pending
            .extend(data.iter().map(|&sample| (i16::from(sample) - 128) << 8));
        if self.pending.len() < BLOCK {
            return;
        }
        let length = self.sink.len();
        if length == 0 || length >= MAX_PENDING {
            // Buffer 80 ms after an underrun; cap latency if the UART clock drifts.
            self.sink.clear();
            self.sink
                .append(SamplesBuffer::new(1, RATE, vec![0i16; 4 * BLOCK]));
            self.sink.play();
        }
        self.sink.append(SamplesBuffer::new(
            1,
            RATE,
            std::mem::take(&mut self.pending),
        ));
    }

    pub fn beep(&self, command: u32) {
        let milliseconds = (command >> 16) & 0xfff;
        if milliseconds == 0 || self.sink.len() >= 4 {
            return;
        }
        let frequency = 1_000_000.0 / (8.0 * f64::from((command & 0xfff) + 1));
        let tone = (0..milliseconds * RATE / 1000)
            .map(|index| {
                let phase = f64::from(index) * frequency / f64::from(RATE);
                if phase.fract() < 0.5 { 1310i16 } else { -1310 }
            })
            .collect::<Vec<_>>();
        self.sink.append(SamplesBuffer::new(1, RATE, tone));
        self.sink.play();
    }
}
