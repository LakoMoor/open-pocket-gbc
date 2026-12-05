`timescale 1ns/1ps
module tb_state_memory;
    reg clk = 0;
    always #5 clk = ~clk;

    reg en_a = 1, en_b = 1, we_a = 0, we_b = 0, snapshot_owner = 0;
    reg [6:0] addr_a = 7'h2a, addr_b = 7'h57;
    reg [7:0] data_a = 8'h3c, data_b = 8'hc7;
    wire [7:0] q_a, q_b, blk_a, blk_b;

    dpram #(.addr_width(7)) ram (
        .clock_a(clk), .clken_a(en_a), .address_a(addr_a), .wren_a(we_a), .data_a(data_a), .q_a(q_a),
        .clock_b(clk), .clken_b(en_b), .address_b(addr_b), .wren_b(we_b), .data_b(data_b), .q_b(q_b)
    );
    dpram_blk #(.addr_width(7)) block_ram (
        .clock_a(clk), .clken_a(en_a), .address_a(addr_a), .wren_a(we_a), .data_a(data_a), .q_a(blk_a),
        .clock_b(clk), .clken_b(snapshot_owner), .address_b(addr_b), .wren_b(we_b), .data_b(data_b), .q_b(blk_b)
    );

    reg [9:0] bus_addr = 10'd34;
    reg [63:0] bus_in = 64'h0123456789abcdef;
    reg bus_write = 0, bus_reset = 0;
    wire [63:0] bus_out;
    wire [12:5] restored;
    eReg_SavestateV #(.index(3), .Adr(31), .upper(12), .lower(5), .def(64'h620)) state_register (
        .clk(clk), .BUS_Din(bus_in), .BUS_Adr(bus_addr), .BUS_wren(bus_write), .BUS_rst(bus_reset),
        .BUS_Dout(bus_out), .Din(8'h96), .Dout(restored)
    );

    task tick;
        @(posedge clk);
        #1;
    endtask

    task check_ram(input [7:0] expected_a, expected_b);
        if ({q_a, q_b} !== {expected_a, expected_b})
            $fatal(1, "RAM: expected A=%h B=%h, got %h %h", expected_a, expected_b, q_a, q_b);
    endtask

    initial begin
        we_a = 1;
        we_b = 1;
        tick();
`ifdef SAVESTATES
        check_ram(8'h3c, 8'hc7);
        if (bus_out !== 64'h12c0 || restored !== 8'h31) $fatal(1, "State register read/default");
        we_a = 0;
        we_b = 0;
        addr_a = 7'h57;
        addr_b = 7'h2a;
        bus_write = 1;
        tick();
        check_ram(8'hc7, 8'h3c);
        if (restored !== bus_in[12:5]) $fatal(1, "State register did not restore addressed bits");

        en_a = 0;
        en_b = 0;
        we_a = 1;
        we_b = 1;
        bus_addr = 10'd31;
        bus_in = 0;
        tick();
        check_ram(8'hc7, 8'h3c);
        if (bus_out !== 0 || restored !== 8'h6f) $fatal(1, "An unrelated bus address changed the restored value");

        bus_reset = 1;
        bus_addr = 10'd34;
        en_a = 1;
        en_b = 1;
        we_a = 0;
        we_b = 0;
        tick();
        check_ram(8'hc7, 8'h3c);
        if (restored !== 8'h31) $fatal(1, "Reset must take priority over restore");

        addr_a = 7'h2a;
        addr_b = 7'h57;
        snapshot_owner = 1;
        en_a = 0;
        we_b = 1;
        tick();
        if (blk_b !== 8'hc7) $fatal(1, "Shared block RAM did not accept the state write");
        snapshot_owner = 0;
        tick();
        if (blk_a !== 8'h3c) $fatal(1, "Normal core reads must be refreshed before the first resumed CE");
        en_a = 1;
        addr_a = 7'h57;
        tick();
        if (blk_a !== 8'hc7) $fatal(1, "Core cannot see restored data");
`else
        check_ram(8'h3c, 8'h00);
        if ({blk_a, blk_b} !== 16'h3c00) $fatal(1, "Snapshot port must stay disabled by default");
        we_a = 0;
        addr_b = addr_a;
        bus_write = 1;
        tick();
        check_ram(8'h3c, 8'h00);
        if (bus_out !== 0 || restored !== 8'h31) $fatal(1, "State bus must stay disabled by default");
`endif
        $display("State register and cartridge RAM access passed");
        $finish;
    end
endmodule
