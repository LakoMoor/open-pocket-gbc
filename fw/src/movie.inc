// One byte per nominal GB frame, with a ROM/config fingerprint and payload CRC.
// The file's slot increases on each recording so previous captures stay intact.
#define MOVIE_ADDR     0x620000u
#define MOVIE_LIMIT    32768u
#define MOVIE_SLOTS    100
#define MOVIE_MAGIC    0x314d504fu  // OPM1

typedef struct {
    uint32_t magic, rom_crc, mode, frames, input_crc;
} movie_header_t;

static uint32_t movie_crc(const volatile uint8_t *bytes, uint32_t count) {
    static const uint32_t nibble[16] = {
        0x00000000u, 0x1db71064u, 0x3b6e20c8u, 0x26d930acu,
        0x76dc4190u, 0x6b6b51f4u, 0x4db26158u, 0x5005713cu,
        0xedb88320u, 0xf00f9344u, 0xd6d6a3e8u, 0xcb61b38cu,
        0x9b64c2b0u, 0x86d3d2d4u, 0xa00ae278u, 0xbdbdf21cu,
    };
    uint32_t crc = 0xffffffffu;
    while (count--) {
        crc ^= *bytes++;
        crc = (crc >> 4) ^ nibble[crc & 15u];
        crc = (crc >> 4) ^ nibble[crc & 15u];
    }
    return ~crc;
}

static int movie_available(void) {
    return (REG_ID & 0x100u) && game.loaded && game.cart_type == 0 &&
           game.rom_bytes == 0x8000 && !game.save_bytes && !npatch &&
           !set.link_en && !set.vprinter;
}

static uint8_t movie_pad(uint32_t keys) {
    unsigned a = !!(keys & (K_A | K_X)), b = !!(keys & (K_B | K_Y));
    if (set.swap_ab) { unsigned old_a = a; a = b; b = old_a; }
    return (uint8_t)(a | (b << 1) | (keys & (K_SEL | K_START)) |
                     ((keys & (K_UP | K_DOWN)) << 2) | ((keys & K_LEFT) >> 1) | ((keys & K_RIGHT) >> 3));
}

static int movie_scan_slots(uint32_t crc, uint8_t *present) {
    DIR dir;
    if (f_opendir(&dir, "/Movies") != FR_OK) return -1;
    char prefix[13];
    sfmt(prefix, sizeof prefix, "%08x-", crc);
    FILINFO info;
    int last = -1;
    while (f_readdir(&dir, &info) == FR_OK && info.fname[0]) {
        const char *name = info.fname;
        if ((info.fattrib & AM_DIR) || strlen(name) != 15 || strncasecmp(name, prefix, 9) ||
            strcasecmp(name + 11, ".opm")) continue;
        int a = name[9] - '0', b = name[10] - '0';
        if (a < 0 || a > 9 || b < 0 || b > 9) continue;
        int slot = 10 * a + b;
        if (present) present[slot] = 1;
        if (slot > last) last = slot;
    }
    f_closedir(&dir);
    return last;
}

static int movie_load(const char *path, movie_header_t *header, volatile uint8_t *data) {
    FIL file;
    if (f_open(&file, path, FA_READ) != FR_OK) return 0;
    movie_header_t found;
    UINT count;
    int result = f_read(&file, &found, sizeof found, &count) == FR_OK && count == sizeof found &&
                 found.magic == MOVIE_MAGIC && found.rom_crc == header->rom_crc && found.mode == header->mode &&
                 found.frames && found.frames <= MOVIE_LIMIT && f_size(&file) == sizeof found + found.frames &&
                 f_read(&file, (void *)data, found.frames, &count) == FR_OK && count == found.frames &&
                 movie_crc(data, found.frames) == found.input_crc;
    f_close(&file);
    if (result) *header = found;
    return result;
}

static int movie_store(const char *path, const movie_header_t *header, const volatile uint8_t *data) {
    FIL file;
    if (f_open(&file, path, FA_CREATE_NEW | FA_WRITE) != FR_OK) return 0;
    UINT count;
    int result = f_write(&file, header, sizeof *header, &count) == FR_OK && count == sizeof *header &&
                 f_write(&file, (const void *)data, header->frames, &count) == FR_OK && count == header->frames;
    if (f_close(&file) != FR_OK) result = 0;
    if (!result) f_unlink(path);
    return result;
}

static int movie_wait_ready(void) {
    uint32_t start = ms_now();
    while (!(REG_MOVIE & 1)) {
        if (ms_now() - start > 100) return 0;
        REG_WAIT = 1;
        (void)REG_WAIT;
    }
    return 1;
}

// A negative slot starts a new recording.
static void movie_run(int slot) {
    if (!movie_available()) return;
    int playback = slot >= 0;
    if (scr_on) scr_stop();
    if (!sd_mounted) sd_mount();
    const char *error = "Insert a writable SD card";
    char path[40] = "";
    volatile uint8_t *samples = sdram(MOVIE_ADDR);
    movie_header_t header = { .magic = MOVIE_MAGIC, .mode = set.sys_mode | (uint32_t)set.fast_boot << 2 };
    if (!sd_mounted) goto done;
    error = "Could not open Movies on SD";

    header.rom_crc = movie_crc(sdram(ROM_BASE), game.rom_bytes);
    if (playback) {
        sfmt(path, sizeof path, "/Movies/%08x-%02d.opm", header.rom_crc, slot);
        if (!movie_load(path, &header, samples)) {
            error = "Invalid movie or boot mode";
            goto done;
        }
    } else {
        slot = movie_scan_slots(header.rom_crc, 0) + 1;
        if (slot >= MOVIE_SLOTS) { error = "Movie slots full for this ROM"; goto done; }
        FRESULT dir = f_mkdir("/Movies");
        if (dir != FR_OK && dir != FR_EXIST) goto done;
        sfmt(path, sizeof path, "/Movies/%08x-%02d.opm", header.rom_crc, slot);
    }

    game.rewind_count = 0;
    message_screen(playback ? "Play Input Movie" : "Record Input Movie", "S1 or remote MENU stops");
    wait_release();
    wait_ms(650);
    uint32_t saved = ctrl;
    ctrl = (ctrl | C_CORE_RST | C_MOVIE) & ~(C_PAUSE | C_FAST | C_SLOW | C_OSD | C_DIM);
    ctrl_write();
    wait_ms(10);                         // leave the core clock running throughout reset
    REG_MOVIE = playback ? samples[0] : 0;
    ctrl_bits(C_CORE_RST, 0);

    uint32_t frames = 0;
    uint32_t limit = playback ? header.frames : MOVIE_LIMIT;
    if (!playback) samples[0] = 0;
    int ready;
    while ((ready = movie_wait_ready())) {
        frames++;
        uint32_t keys = REG_IN & 0xffff;
        if (frames >= limit || (keys & (K_S1 | K_UMENU))) break;
        uint8_t buttons = playback ? samples[frames] : movie_pad(keys);
        if (!playback) samples[frames] = buttons;
        REG_MOVIE = buttons;
    }
    ctrl = saved;
    ctrl_write();
    wait_release();
    if (!ready) error = "Frame scheduler timed out";
    else if (!playback) {
        header.frames = frames;
        header.input_crc = movie_crc(samples, frames);
        error = movie_store(path, &header, samples) ? 0 : "Could not write movie";
    } else error = 0;
    if (!error) logf("input movie: %u frames, %s\n", frames, path);

done:
    if (error) logf("input movie error: %s\n", error);
    message_screen(error ? "Input Movie" : playback ? "Playback finished" : "Recording saved",
                   error ? error : path);
    wait_ms(1250);
    osd_invalidate();
}
