// Generic RAMs replacing the Altera altsyncram wrappers (dpram.vhd / spram.vhd).
// Port B is enabled in SAVESTATES builds. The core pauses normal writes during
// state transfer, so the two ports never write the same location concurrently.
// Read is synchronous with write-through, like altsyncram NEW_DATA_NO_NBE_READ.
//
// The MiSTer core clocks some RAMs with clk_sys & ce. Because ce is produced on the
// falling edge of clk_sys, that gated edge coincides with a rising edge of clk_sys
// where ce is high, so clock_a = clk_sys with clken_a = ce behaves identically.

module dpram #(
    parameter addr_width = 8,
    parameter data_width = 8,
    parameter mem_init_file = " ",
    parameter shared_snapshot_port = 0
) (
    input                       clock_a,
    input                       clken_a = 1'b1,
    input      [addr_width-1:0] address_a,
    input      [data_width-1:0] data_a = '0,
    input                       wren_a = 1'b0,
    output reg [data_width-1:0] q_a,

    input                       clock_b = 1'b0,
    input                       clken_b = 1'b1,
    input      [addr_width-1:0] address_b = '0,
    input      [data_width-1:0] data_b = '0,
    input                       wren_b = 1'b0,
    output     [data_width-1:0] q_b
);
`ifdef SAVESTATES
    if (shared_snapshot_port) begin
        snapshot_ram #(addr_width, data_width) ram (
            .clk(clock_a), .core_en(clken_a), .core_addr(address_a), .core_data(data_a), .core_we(wren_a),
            .state_active(clken_b), .state_addr(address_b), .state_data(data_b), .state_we(wren_b), .q(q_a)
        );
        assign q_b = q_a;
    end else begin
`endif
    reg [data_width-1:0] mem [0:(1<<addr_width)-1];

    always @(posedge clock_a) begin
        if (clken_a) begin
            if (wren_a) begin
                mem[address_a] <= data_a;
                q_a <= data_a;
            end else begin
                q_a <= mem[address_a];
            end
        end
    end

`ifdef SAVESTATES
    reg [data_width-1:0] state_q;
    always @(posedge clock_b) begin
        if (clken_b) begin
            if (wren_b) mem[address_b] <= data_b;
            state_q <= wren_b ? data_b : mem[address_b];
        end
    end
    assign q_b = state_q;
    end
`else
    assign q_b = '0;
`endif
endmodule

// Same as dpram, forced into block RAM.
module dpram_blk #(
    parameter addr_width = 8,
    parameter data_width = 8
) (
    input                       clock_a,
    input                       clken_a = 1'b1,
    input      [addr_width-1:0] address_a,
    input      [data_width-1:0] data_a = '0,
    input                       wren_a = 1'b0,
    output reg [data_width-1:0] q_a,

    input                       clock_b = 1'b0,
    input                       clken_b = 1'b1,
    input      [addr_width-1:0] address_b = '0,
    input      [data_width-1:0] data_b = '0,
    input                       wren_b = 1'b0,
    output     [data_width-1:0] q_b
);
`ifdef SAVESTATES
    snapshot_ram #(addr_width, data_width, "block") ram (
        .clk(clock_a), .core_en(clken_a), .core_addr(address_a), .core_data(data_a), .core_we(wren_a),
        .state_active(clken_b), .state_addr(address_b), .state_data(data_b), .state_we(wren_b), .q(q_a)
    );
    assign q_b = q_a;
`else
    (* ram_style = "block" *)
    reg [data_width-1:0] mem [0:(1<<addr_width)-1];

    always @(posedge clock_a) begin
        if (clken_a) begin
            if (wren_a) begin
                mem[address_a] <= data_a;
                q_a <= data_a;
            end else begin
                q_a <= mem[address_a];
            end
        end
    end

    assign q_b = '0;
`endif
endmodule

`ifdef SAVESTATES
// The core is stopped while the state port owns these synchronous RAMs.
// One physical port avoids a second writer in the Gowin BRAM mapping.
module snapshot_ram #(
    parameter ADDR_WIDTH = 8,
    parameter DATA_WIDTH = 8,
    parameter RAM_STYLE = "auto"
) (
    input clk,
    input core_en,
    input [ADDR_WIDTH-1:0] core_addr,
    input [DATA_WIDTH-1:0] core_data,
    input core_we,
    input state_active,
    input [ADDR_WIDTH-1:0] state_addr,
    input [DATA_WIDTH-1:0] state_data,
    input state_we,
    output reg [DATA_WIDTH-1:0] q
);
    (* ram_style = RAM_STYLE *) reg [DATA_WIDTH-1:0] mem [0:(1<<ADDR_WIDTH)-1];
    reg state_was_active = 0;
    wire [ADDR_WIDTH-1:0] addr = state_active ? state_addr : core_addr;
    wire [DATA_WIDTH-1:0] data = state_active ? state_data : core_data;
    wire write = state_active ? state_we : core_en && core_we;

    always @(posedge clk) begin
        state_was_active <= state_active;
        // Refresh the normal read before the first resumed core clock enable.
        if (state_active || core_en || state_was_active) begin
            if (write) mem[addr] <= data;
            q <= write ? data : mem[addr];
        end
    end
endmodule
`endif

// Boot ROM: 4 KB, CGB at $000-$8FF, DMG at $900, SGB at $A00 (SameBoy based, MIT).
module boot_rom (
    input             clk,
    input      [11:0] addr,
    output reg  [7:0] q
);
    reg [7:0] rom [0:4095];
    initial $readmemh("rtl/gb_port/boot_rom.hex", rom);
    always @(posedge clk) q <= rom[addr];
endmodule
