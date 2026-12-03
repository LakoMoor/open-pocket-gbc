; Play one Game Boy APU channel at a time: pulse 1, pulse 2, wave, noise.
; Each channel sounds for one second, followed by a short gap.
SECTION "Header", ROM0[$100]
    nop
    jp Start
    ds $150 - @, 0

SECTION "Test", ROM0[$150]
Start:
    di
    ld sp, $dfff
    xor a
    ldh [$ff40], a
    ld a, $80
    ldh [$ff26], a
    ld a, $77
    ldh [$ff24], a
    ld hl, Wave
    ld c, $30
.CopyWave:
    ld a, [hli]
    ldh [c], a
    inc c
    bit 6, c
    jr z, .CopyWave
    ld a, $80
    ldh [$ff40], a
.Loop:
    ld a, $11
    ldh [$ff25], a
    xor a
    ldh [$ff10], a
    ld a, $80
    ldh [$ff11], a
    ld a, $a0
    ldh [$ff12], a
    ld a, $d6
    ldh [$ff13], a
    ld a, $86
    ldh [$ff14], a
    call Listen

    ld a, $22
    ldh [$ff25], a
    ld a, $40
    ldh [$ff16], a
    ld a, $a0
    ldh [$ff17], a
    ld a, $9d
    ldh [$ff18], a
    ld a, $87
    ldh [$ff19], a
    call Listen

    ld a, $44
    ldh [$ff25], a
    ld a, $80
    ldh [$ff1a], a
    ld a, $20
    ldh [$ff1c], a
    ld a, $52
    ldh [$ff1d], a
    ld a, $87
    ldh [$ff1e], a
    call Listen

    ld a, $88
    ldh [$ff25], a
    ld a, $a0
    ldh [$ff21], a
    ld a, $52
    ldh [$ff22], a
    ld a, $80
    ldh [$ff23], a
    call Listen
    jp .Loop

Listen:
    ld b, 60
    call WaitFrames
    xor a
    ldh [$ff25], a
    ld b, 18
WaitFrames:
.WaitVisible:
    ldh a, [$ff44]
    cp 144
    jr nc, .WaitVisible
.WaitVBlank:
    ldh a, [$ff44]
    cp 144
    jr c, .WaitVBlank
    dec b
    jr nz, .WaitVisible
    ret

Wave:
    db $89, $ab, $cd, $ef, $ff, $ed, $cb, $a9
    db $87, $65, $43, $21, $00, $12, $34, $56
