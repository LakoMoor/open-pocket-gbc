// Run the GB core for one nominal frame per input write. The frame length is
// independent of LCD enable and CGB CPU double speed. No buffer RAM is needed.
module input_movie #(
    parameter integer FRAME_TICKS = 70224
) (
    input             clk,
    input             enable,
    input             core_reset,
    input             ce,
    input             advance,
    input       [7:0] next_buttons,
    output reg  [7:0] buttons,
    output            ready,
    output            hold
);
    localparam integer TICK_BITS = $clog2(FRAME_TICKS);
    localparam [TICK_BITS-1:0] LAST_TICK = TICK_BITS'(FRAME_TICKS - 1);
    reg [TICK_BITS-1:0] ticks;
    reg running;

    assign ready = enable && !running;
    assign hold = ready && !core_reset;

    always @(posedge clk) begin
        if (!enable) begin
            ticks <= 0;
            running <= 0;
            buttons <= 0;
        end else if (advance && !running) begin
            buttons <= next_buttons;
            running <= 1;
        end else if (running && !core_reset && ce) begin
            if (ticks == LAST_TICK) begin
                ticks <= 0;
                running <= 0;
            end else
                ticks <= ticks + 1'b1;
        end
    end
endmodule
