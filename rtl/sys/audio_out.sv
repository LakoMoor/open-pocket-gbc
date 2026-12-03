// Game Boy audio -> 48 kHz samples for HDMI.
// Two one-pole low-pass stages at the 4 MHz APU rate (~40 kHz corner) then decimation.
// clk_audio is generated here (clk_sys / 703 = 48.009 kHz); samples change on its
// falling edge so the HDMI core can safely capture them on the rising edge.
module audio_out (
    input             clk,          // clk_sys 33.75 MHz
    input             ce,           // 4 MHz
    input             mute,
    input       [1:0] stereo,       // original, narrow, or mono
    input       [2:0] volume,       // 0..4 = 0, 25, 50, 75, 100 %
    input      [15:0] in_l,
    input      [15:0] in_r,
    output reg        clk_audio,
    output reg [15:0] out_l,
    output reg [15:0] out_r,
    output reg        smp,          // one clock per 48 kHz sample
    output reg  [7:0] mono8         // (left + right) / 2, unsigned 8 bit, before the volume (USB stream)
);

reg signed [19:0] l1, r1, l2, r2;
always @(posedge clk) begin
    if (ce) begin
        l1 <= l1 + (($signed({in_l, 4'd0}) - l1) >>> 4);
        r1 <= r1 + (($signed({in_r, 4'd0}) - r1) >>> 4);
        l2 <= l2 + ((l1 - l2) >>> 4);
        r2 <= r2 + ((r1 - r2) >>> 4);
    end
end

function automatic signed [15:0] gain(input signed [15:0] x, input [2:0] level);
    case (level)
        3'd0:    gain = 16'sd0;
        3'd1:    gain = x >>> 2;
        3'd2:    gain = x >>> 1;
        3'd3:    gain = (x >>> 1) + (x >>> 2);
        default: gain = x;
    endcase
endfunction

wire signed [15:0] left = l2[19:4], right = r2[19:4];
wire signed [16:0] mono = left + right;
wire signed [15:0] center = mono[16:1];
wire signed [15:0] mix_l = stereo == 2 ? center :
                           stereo == 1 ? (left >>> 1) + (center >>> 1) : left;
wire signed [15:0] mix_r = stereo == 2 ? center :
                           stereo == 1 ? (right >>> 1) + (center >>> 1) : right;
// Ramp the effective volume in 1.33 ms steps. Pause keeps the filtered samples
// available until the ramp reaches silence, even though the APU stops ticking.
reg [2:0] level = 0;
reg [5:0] ramp_tick = 0;
wire [2:0] target = mute ? 3'd0 : (volume > 4 ? 3'd4 : volume);
reg [9:0] div = 0;
always @(posedge clk) begin
    if (div == 10'd702) div <= 0;
    else div <= div + 1'd1;
    smp <= 0;
    if (div == 10'd0)   clk_audio <= 1;
    if (div == 10'd351) begin
        clk_audio <= 0;
        ramp_tick <= ramp_tick + 1'b1;
        if (ramp_tick == 0) begin
            if (level < target) level <= level + 1'b1;
            if (level > target) level <= level - 1'b1;
        end
        out_l <= gain(mix_l, level);
        out_r <= gain(mix_r, level);
        mono8 <= mute ? 8'h80 : mono[16:9] ^ 8'h80;
        smp   <= 1;
    end
end

endmodule
