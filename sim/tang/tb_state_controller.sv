`timescale 1ns/1ps
module tb_state_controller;
    reg clk = 0;
    always #5 clk = ~clk;
    reg reset_in = 1, save = 0, load = 0, vsync = 0;
    reg [7:0] cart_size = 8'hff;
    localparam [25:0] BASE = 26'h190000;
    wire reset_out, loaded, busy, sleep;
    wire [63:0] bus_din;
    wire [9:0] bus_addr;
    wire bus_write, bus_reset;
    wire [19:0] ram_addr;
    wire [4:0] ram_read, ram_write;
    wire [15:0] ram_wdata;
    wire [63:0] state_wdata;
    wire [25:0] state_addr;
    wire state_rnw, state_req;
    wire [7:0] state_be;
    reg [63:0] state_rdata = 0;
    reg state_done = 0, sdram_pending = 0;
    reg [63:0] state_store [0:32767];
    reg checking_restore = 0;
    integer slot_word, bank, lane;
    integer register_writes = 0;
    integer ram_writes [0:4];
    reg [7:0] wram_q, vram_q, oam_q, zram_q;
    reg [15:0] cram_q;
    reg cart_busy = 0;

    function automatic [7:0] data_at(input [7:0] region, input [19:0] address);
        data_at = address[7:0] ^ address[15:8] ^ region;
    endfunction

    gb_savestates controller (
        .clk(clk), .reset_in(reset_in), .reset_out(reset_out), .load_done(loaded),
        .increaseSSHeaderCount(1'b1), .save(save), .load(load), .savestate_address({6'd0, BASE}),
        .savestate_busy(busy), .cart_ram_size(cart_size), .lcd_vsync(vsync),
        .BUS_Din(bus_din), .BUS_Adr(bus_addr), .BUS_wren(bus_write), .BUS_rst(bus_reset),
        .BUS_Dout({54'h0123456789abcd, bus_addr}), .loading_savestate(), .saving_savestate(),
        .sleep_savestate(sleep), .clock_ena_in(!sleep), .memory_busy(cart_busy),
        .Save_RAMAddr(ram_addr), .Save_RAMRdEn(ram_read), .Save_RAMWrEn(ram_write), .Save_RAMWriteData(ram_wdata),
        .Save_RAMReadData_WRAM(wram_q), .Save_RAMReadData_VRAM(vram_q), .Save_RAMReadData_ORAM(oam_q),
        .Save_RAMReadData_ZRAM(zram_q), .Save_RAMReadData_CRAM(cram_q), .bus_out_Din(state_wdata),
        .bus_out_Dout(state_rdata), .bus_out_Adr(state_addr), .bus_out_rnw(state_rnw),
        .bus_out_ena(state_req), .bus_out_be(state_be), .bus_out_done(state_done)
    );

    always @(posedge clk) begin
        state_done <= sdram_pending;
        sdram_pending <= state_req;
        if (state_req) begin
            if (state_addr < BASE || state_addr >= BASE + 26'h10000 || state_addr[0])
                $fatal(1, "Unaligned or invalid address %h", state_addr);
            slot_word = (state_addr - BASE) >> 1;
            if (state_rnw) state_rdata <= state_store[slot_word];
            else for (lane = 0; lane < 8; lane = lane + 1)
                if (state_be[lane]) state_store[slot_word][lane*8+:8] <= state_wdata[lane*8+:8];
        end

        wram_q <= data_at(8'h19, ram_addr);
        vram_q <= data_at(8'h36, ram_addr);
        oam_q <= data_at(8'h53, ram_addr);
        zram_q <= data_at(8'h70, ram_addr);
        cart_busy <= !cart_busy && (ram_read[4] || ram_write[4]);
        if (!cart_busy && ram_read[4])
            cram_q <= {data_at(8'h8d, ram_addr + 1), data_at(8'h8d, ram_addr)};
        if ((ram_read[4] || ram_write[4]) && cart_size == 8'hff)
            $fatal(1, "Snapshot tried to access cartridge RAM on a RAM-less cartridge");

        if (bus_write) begin
            if (!checking_restore || bus_addr !== 10'(register_writes) || bus_din !== {54'h0123456789abcd, bus_addr})
                $fatal(1, "Incorrect restored register %d: %h", bus_addr, bus_din);
            register_writes <= register_writes + 1;
        end
        for (bank = 0; bank < 5; bank = bank + 1) begin
            if (ram_write[bank] && (bank != 4 || !cart_busy)) begin
                if (!checking_restore || ram_addr !== 20'(ram_writes[bank]))
                    $fatal(1, "Unexpected write to RAM region %d address %h, count %h", bank, ram_addr, ram_writes[bank]);
                if (ram_wdata[7:0] !== data_at(8'(8'h19 + 8'h1d * bank), ram_addr))
                    $fatal(1, "Low byte mismatch in RAM region %d address %h: got %h", bank, ram_addr, ram_wdata[7:0]);
                if (bank == 4 && ram_wdata[15:8] !== data_at(8'h8d, ram_addr + 1))
                    $fatal(1, "Cartridge high byte mismatch at %h", ram_addr);
                ram_writes[bank] <= ram_writes[bank] + (bank == 4 ? 2 : 1);
            end
        end
    end

    task capture;
        @(negedge clk);
        save = 1;
        @(negedge clk);
        save = 0;
        repeat (8) @(negedge clk);
        if (!busy || sleep) $fatal(1, "Capture must wait for VBlank before pausing");
        vsync = 1;
        @(negedge clk);
        vsync = 0;
        wait (!busy);
    endtask

    task restore(input integer expected_cram_bytes);
        @(negedge clk);
        register_writes = 0;
        for (integer n = 0; n < 5; n = n + 1) ram_writes[n] = 0;
        checking_restore = 1;
        load = 1;
        @(negedge clk);
        load = 0;
        wait (loaded);
        if (!reset_out || bus_reset) $fatal(1, "Restored register values were reset instead of applied");
        wait (!busy);
        checking_restore = 0;
        if (register_writes != 64 || ram_writes[0] != 32768 || ram_writes[1] != 16384 ||
            ram_writes[2] != 160 || ram_writes[3] != 128 || ram_writes[4] != expected_cram_bytes)
            $fatal(1, "Incomplete snapshot restore");
    endtask

    initial begin
        repeat (4) @(negedge clk);
        if (!reset_out || !bus_reset) $fatal(1, "Cold boot reset not passed through");
        reset_in = 0;
        capture();
        restore(0);
        cart_size = 8'h00; // MBC2 cartridge RAM
        capture();
        restore(512);
        cart_size = 8'h05; // 64 KiB cartridge RAM
        capture();
        restore(65536);

        @(negedge clk);
        state_store[0] = 0;
        load = 1;
        @(negedge clk);
        load = 0;
        wait (!busy);
        if (loaded || reset_out || sleep) $fatal(1, "Invalid snapshot caused a restore");

        @(negedge clk);
        save = 1;
        @(negedge clk);
        save = 0;
        if (!busy) $fatal(1, "Expected capture to wait for VBlank");
        reset_in = 1;
        @(negedge clk);
        if (busy || sleep || !reset_out || !bus_reset) $fatal(1, "Reset did not abort and clear the pending capture");
        $display("Snapshot controller restored all registers and RAM, including MBC2 and 64 KiB cartridge RAM");
        $finish;
    end
    initial #10000000 $fatal(1, "Snapshot controller timed out");
endmodule
