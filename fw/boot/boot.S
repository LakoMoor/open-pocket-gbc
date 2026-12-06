# Boot ROM (0x01000000): copies the firmware from SPI flash 0x100000 to SDRAM 0x780000.
# Flash image: u32 length in bytes, then the code; the code is copied and started at 0x780000.
    .section .text
    .globl _start
_start:
    li   a0, 0x02000000
    li   t0, 1                  # flash CS, SCK = clk/2
    sw   t0, 0x28(a0)
    li   t1, 0xAB               # release deep power-down after a warm FPGA reload
    sw   t1, 0x20(a0)
    lw   zero, 0x20(a0)         # wait for the command byte before dropping CS
    sw   zero, 0x28(a0)
    lw   t1, 0x08(a0)           # wait across two ms ticks even if there is input
    li   t2, 2
2:  lw   a2, 0x08(a0)
    sub  a2, a2, t1
    bltu a2, t2, 2b
    sw   t0, 0x28(a0)
    li   t0, 0x03               # READ
    sw   t0, 0x20(a0)
    li   t0, 0x10               # address 0x100000
    sw   t0, 0x20(a0)
    sw   zero, 0x20(a0)
    sw   zero, 0x20(a0)
    lw   a2, 0x24(a0)           # length
    beqz a2, bad_firmware
    andi t1, a2, 3
    bnez t1, bad_firmware
    li   t1, 0x70000            # firmware SDRAM region (see fw/src/link.ld)
    bltu t1, a2, bad_firmware
    li   a1, 0x780000
    add  a2, a2, a1
1:  lw   t0, 0x24(a0)
    sw   t0, 0(a1)
    addi a1, a1, 4
    bltu a1, a2, 1b
    sw   zero, 0x28(a0)         # CS off
    li   t0, 0x780000
    jr   t0

bad_firmware:
    sw   zero, 0x28(a0)
    li   t0, 33                 # "!" over UART
    sw   t0, 0x30(a0)
    li   t0, 10
    sw   t0, 0x30(a0)
3:  j    3b
