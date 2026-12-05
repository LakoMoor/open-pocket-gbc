`timescale 1ns/1ps
module tb_state_sdram;
    reg clk = 0;
    always #5 clk = ~clk;
    reg reset = 1;
    wire ready;

    localparam [25:0] FIRST = 26'h190000, LAST = 26'h1bfffe;
    localparam [20:0] CART_WORD = 21'h180000, FB_WORD = 21'h1c0000;
    reg state_ena = 0, state_rnw = 0;
    reg [25:0] state_addr = 0;
    reg [63:0] state_wdata = 0;
    reg [7:0] state_be = 0;
    wire [63:0] state_rdata;
    wire state_done;
    wire state_req, state_we, state_ack, state_rvalid;
    wire [20:0] state_mem_addr;
    wire [31:0] state_mem_wdata;
    wire [3:0] state_mem_be;
    reg ss_cram_active = 0, ss_cram_rd = 0, ss_cram_wr = 0;
    reg [19:0] ss_cram_addr = 0;
    reg [15:0] ss_cram_wdata = 0;
    wire [15:0] ss_cram_rdata;
    wire ss_cram_busy, ss_cram_req, ss_cram_we, ss_cram_ack, ss_cram_rvalid;
    wire [20:0] ss_cram_mem_addr;
    wire [31:0] ss_cram_mem_wdata;
    wire [3:0] ss_cram_mem_be;

    reg rv_req = 0, rv_we = 0;
    reg [20:0] rv_addr = CART_WORD;
    reg [31:0] rv_wdata = 0;
    wire rv_ack, rv_rvalid;
    reg cart_wr = 0;
    reg line_req = 0;
    wire [31:0] lb_q;
    wire lp_req, lp_ack, lp_we, lp_rvalid;
    wire [20:0] lp_addr;
    wire [31:0] lp_wdata, lp_rdata;
    wire [3:0] lp_be;
    wire sclk, cke, cs, ras, cas, we;
    wire [3:0] dqm;
    wire [10:0] addr;
    wire [1:0] ba;
    wire [31:0] dq;

    state_sdram snapshot (
        .clk(clk), .reset(reset), .state_ena(state_ena), .state_rnw(state_rnw),
        .state_addr(state_addr), .state_wdata(state_wdata), .state_be(state_be),
        .state_rdata(state_rdata), .state_done(state_done), .mem_req(state_req),
        .mem_we(state_we), .mem_addr(state_mem_addr), .mem_wdata(state_mem_wdata),
        .mem_be(state_mem_be), .mem_ack(state_ack), .mem_rdata(lp_rdata), .mem_rvalid(state_rvalid)
    );
    state_cram snapshot_cram (
        .clk(clk), .reset(reset), .active(ss_cram_active),
        .cram_rd(ss_cram_rd), .cram_wr(ss_cram_wr), .cram_addr(ss_cram_addr), .cram_wdata(ss_cram_wdata),
        .cram_rdata(ss_cram_rdata), .cram_busy(ss_cram_busy),
        .mem_req(ss_cram_req), .mem_we(ss_cram_we), .mem_addr(ss_cram_mem_addr),
        .mem_wdata(ss_cram_mem_wdata), .mem_be(ss_cram_mem_be), .mem_ack(ss_cram_ack),
        .mem_rdata(lp_rdata), .mem_rvalid(ss_cram_rvalid)
    );
    memsys arbiter (
        .clk(clk), .reset(reset), .lp_req(lp_req), .lp_ack(lp_ack), .lp_we(lp_we), .lp_addr(lp_addr),
        .lp_wdata(lp_wdata), .lp_be(lp_be), .lp_rdata(lp_rdata), .lp_rvalid(lp_rvalid),
        .wq_empty(1'b1), .wq_addr(21'd0), .wq_data(32'd0), .wq_level(6'd0), .wq_pop(),
        .rv_req(rv_req), .rv_we(rv_we), .rv_addr(rv_addr), .rv_wdata(rv_wdata), .rv_be(4'hf),
        .rv_ack(rv_ack), .rv_rvalid(rv_rvalid), .line_req_tgl(line_req), .line_req_no(8'd0), .rd_buf(2'd0),
        .state_req(state_req), .state_we(state_we), .state_addr(state_mem_addr), .state_wdata(state_mem_wdata),
        .state_be(state_mem_be), .state_ack(state_ack), .state_rvalid(state_rvalid),
        .state_cram_req(ss_cram_req), .state_cram_we(ss_cram_we), .state_cram_addr(ss_cram_mem_addr),
        .state_cram_wdata(ss_cram_mem_wdata), .state_cram_be(ss_cram_mem_be),
        .state_cram_ack(ss_cram_ack), .state_cram_rvalid(ss_cram_rvalid),
        .vclk(clk), .lb_raddr(8'd79), .lb_q(lb_q)
    );
    sdram_ctrl #(.INIT_WAIT(12)) controller (
        .clk(clk), .resetn(!reset), .ready(ready), .cart_rd_strobe(1'b0), .cart_wr_strobe(cart_wr),
        .cart_addr({CART_WORD, 2'b01}), .cart_din(8'h5a), .cart_dout(), .lp_block(1'b0), .pd_en(1'b0), .sr_req(1'b0),
        .lp_req(lp_req), .lp_ack(lp_ack), .lp_we(lp_we), .lp_addr(lp_addr), .lp_wdata(lp_wdata), .lp_be(lp_be),
        .lp_rdata(lp_rdata), .lp_rvalid(lp_rvalid), .clk_sdram_p(~clk), .O_sdram_clk(sclk), .O_sdram_cke(cke),
        .O_sdram_cs_n(cs), .O_sdram_ras_n(ras), .O_sdram_cas_n(cas), .O_sdram_wen_n(we),
        .O_sdram_dqm(dqm), .O_sdram_addr(addr), .O_sdram_ba(ba), .IO_sdram_dq(dq)
    );
    sdram_model ram (.clk(sclk), .cke(cke), .cs_n(cs), .ras_n(ras), .cas_n(cas), .we_n(we),
                     .dqm(dqm), .addr(addr), .ba(ba), .dq(dq));

    task snapshot_access(input bit read_op, input [25:0] target, input [63:0] data, input [7:0] mask);
        @(negedge clk);
        state_rnw = read_op;
        state_addr = target;
        state_wdata = data;
        state_be = mask;
        state_ena = 1;
        @(negedge clk);
        state_ena = 0;
        // Request may be arbitrated much later. The source owns its signals again.
        state_wdata = 'x;
        state_addr = 'x;
        state_be = 'x;
        wait (state_done);
    endtask

    task cram_access(input bit read_op, input [19:0] target, input [15:0] value);
        @(negedge clk);
        ss_cram_addr = target;
        ss_cram_wdata = value;
        ss_cram_rd = read_op;
        ss_cram_wr = !read_op;
        @(posedge clk);
        if (!ss_cram_busy) $fatal(1, "Cart RAM request must be acknowledged by asserting busy");
        @(negedge clk);
        ss_cram_rd = 0;
        ss_cram_wr = 0;
        wait (!ss_cram_busy);
    endtask

    task firmware_read(input [20:0] target, input [31:0] expected);
        @(negedge clk);
        rv_we = 0;
        rv_addr = target;
        rv_req = 1;
        wait (rv_ack);
        @(negedge clk);
        rv_req = 0;
        wait (rv_rvalid);
        if (lp_rdata !== expected) $fatal(1, "Firmware read %h, expected %h", lp_rdata, expected);
    endtask

    initial begin
        repeat (4) @(negedge clk);
        reset = 0;
        wait (ready);
        snapshot_access(0, FIRST, 64'h1122334455667788, 8'hff);
        snapshot_access(0, FIRST, 64'haabbccdd00000000, 8'hf0);
        snapshot_access(0, LAST, 64'h8877665544332211, 8'hff);

        @(negedge clk);
        rv_we = 1;
        rv_addr = CART_WORD;
        rv_wdata = 32'hcafebabe;
        rv_req = 1;
        wait (rv_ack);
        @(negedge clk);
        rv_req = 0;
        repeat (8) @(negedge clk);

        // The ordinary cartridge store wins over low-priority traffic. The HDMI
        // fetch and firmware reads must not receive the snapshot read data.
        ram.mem[FB_WORD + 79] = 32'hbada5500;
        cart_wr = 1;
        line_req = 1;
        fork
            begin
                snapshot_access(1, FIRST, 0, 0);
                if (state_rdata !== 64'haabbccdd55667788) $fatal(1, "Snapshot byte mask or word order");
            end
            repeat (12) firmware_read(CART_WORD, 32'hcafe5abe);
        join
        if (lb_q !== 32'hbada5500) $fatal(1, "Framebuffer read mux lost a line word");

        snapshot_access(0, {5'b00000, CART_WORD}, '1, 8'hff);
        snapshot_access(0, 26'h2190000, '1, 8'hff); // would alias FIRST if truncated
        snapshot_access(0, FIRST + 1, '1, 8'hff);
        snapshot_access(0, {5'b00000, FB_WORD}, '1, 8'hff);
        firmware_read(CART_WORD, 32'hcafe5abe);
        snapshot_access(1, FIRST, 0, 0);
        if (state_rdata !== 64'haabbccdd55667788) $fatal(1, "Out-of-range write aliased state memory");
        snapshot_access(1, LAST, 0, 0);
        if (state_rdata !== 64'h8877665544332211) $fatal(1, "Last aligned word pair must be accessible");
        snapshot_access(1, {5'b00000, FB_WORD}, 0, 0);
        if (state_rdata !== 0 || !state_done) $fatal(1, "Invalid snapshot read must finish with an empty header");

        ss_cram_active = 1;
        cram_access(1, 0, 0);
        if (ss_cram_rdata !== 16'h5abe) $fatal(1, "Normal cart write missing in the snapshot");
        cram_access(1, 2, 0);
        if (ss_cram_rdata !== 16'hcafe) $fatal(1, "Wrong upper cart RAM lane");
        fork
            cram_access(0, 2, 16'h8b37);
            snapshot_access(1, LAST, 0, 0);
        join
        if (state_rdata !== 64'h8877665544332211) $fatal(1, "Concurrent CRAM request corrupted snapshot read");
        cram_access(0, 20'h1fffe, 16'h3456);
        cram_access(1, 20'h1fffe, 0);
        if (ss_cram_rdata !== 16'h3456) $fatal(1, "Last cart RAM halfword could not be restored");
        cram_access(0, 20'h20000, 16'hffff);
        cram_access(0, 1, 16'hffff);
        firmware_read(CART_WORD, 32'h8b375abe);
        snapshot_access(1, FIRST, 0, 0);
        if (state_rdata !== 64'haabbccdd55667788) $fatal(1, "Cart RAM writing touched snapshot storage");
        $display("Snapshot SDRAM and cartridge RAM passed lane masks, address bounds and arbitration");
        $finish;
    end
    initial #40000 $fatal(1, "Snapshot bus timed out");
endmodule
