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
}
