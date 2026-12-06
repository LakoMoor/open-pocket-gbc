// CGB background and object palettes. The snapshot engine borrows the CPU
// port while the core is paused. Scanout keeps its independent lookup port.
module cgb_palette (
    input             clk,
    input             clear,
    input       [6:0] cpu_addr,
    input       [7:0] cpu_data,
    input             cpu_write,
    output      [7:0] cpu_q,
    input       [5:0] pixel_addr,
    output     [14:0] pixel_q,
    input             snapshot_active,
    input       [6:0] snapshot_addr,
    input       [7:0] snapshot_data,
    input             snapshot_write,
    output reg  [7:0] snapshot_q
);
    reg [7:0] lo [0:63], hi [0:63];
    reg [63:0] valid_lo = 0, valid_hi = 0;
    wire [6:0] addr = snapshot_active ? snapshot_addr : cpu_addr;
    wire [7:0] data = snapshot_active ? snapshot_data : cpu_data;
    wire write = !clear && (snapshot_active ? snapshot_write : cpu_write);
    wire [5:0] word_addr = addr[6:1];
    wire [7:0] read_lo = valid_lo[word_addr] ? lo[word_addr] : 8'd0;
    wire [7:0] read_hi = valid_hi[word_addr] ? hi[word_addr] : 8'd0;

    always @(posedge clk) begin
        if (clear) begin
            valid_lo <= 0;
            valid_hi <= 0;
        end else if (write) begin
            if (addr[0]) begin
                valid_hi[word_addr] <= 1;
                hi[word_addr] <= data;
            end else begin
                valid_lo[word_addr] <= 1;
                lo[word_addr] <= data;
            end
        end
        snapshot_q <= cpu_q;
    end

    // Invalidate the stored bytes on cold reset without clearing the LUT RAM.
    assign cpu_q = clear ? 8'd0 : addr[0] ? read_hi : read_lo;
    assign pixel_q = {valid_hi[pixel_addr] && !clear ? hi[pixel_addr][6:0] : 7'd0,
                      valid_lo[pixel_addr] && !clear ? lo[pixel_addr] : 8'd0};
endmodule
