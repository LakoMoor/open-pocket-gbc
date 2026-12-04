`timescale 1ns/1ps

module tb_input_movie;
    reg clk = 0;
    always #5 clk = ~clk;

    reg enable = 0, reset = 1, advance = 0;
    reg [7:0] next_buttons = 0;
    wire ce, ce_n, ce_2x, paused, ready, hold;
    wire [7:0] buttons;
    integer ticks = 0;

    input_movie #(.FRAME_TICKS(5)) dut (
        .clk(clk), .enable(enable), .core_reset(reset), .ce(ce),
        .advance(advance), .next_buttons(next_buttons),
        .buttons(buttons), .ready(ready), .hold(hold)
    );
    ce_gen timing (
        .clk_sys(clk), .pause(hold), .fast(1'b0), .slow(1'b0),
        .ce(ce), .ce_n(ce_n), .ce_2x(ce_2x), .paused(paused)
    );

    always @(posedge clk) if (enable && !reset && ce) ticks <= ticks + 1;

    task automatic send(input [7:0] value);
        @(negedge clk);
        next_buttons = value;
        advance = 1;
        @(negedge clk);
        advance = 0;
    endtask

    task automatic check_hold(input integer expected_ticks, input [7:0] expected_buttons);
        wait (ready);
        repeat (20) @(negedge clk);
        if (!paused || ticks != expected_ticks || buttons !== expected_buttons)
            $fatal(1, "expected %d ticks and buttons %h, observed %d and %h",
                   expected_ticks, expected_buttons, ticks, buttons);
    endtask

    initial begin
        repeat (4) @(negedge clk);
        enable = 1;
        send(8'h95);
        repeat (30) @(negedge clk);
        if (ticks != 0 || ready || hold) $fatal(1, "a queued frame must wait for reset to finish");
        reset = 0;
        check_hold(5, 8'h95);
        send(8'h24);
        send(8'hff); // ignore a write while the previous frame is running
        check_hold(10, 8'h24);
        send(8'h00);
        check_hold(15, 8'h00);
        enable = 0;
        repeat (12) @(negedge clk);
        if (paused || ready || hold) $fatal(1, "disabling movie mode must release the core");
        $display("PASS: frame ticks, input latch, busy writes and pause release");
        $finish;
    end

    initial begin #20000; $fatal(1, "test timed out"); end
endmodule
