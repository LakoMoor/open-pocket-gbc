// Access the live cartridge RAM backing store while the Game Boy is paused.
// The snapshot controller moves aligned halfwords. SDRAM writes use byte lanes.
module state_cram #(
    parameter [22:0] CRAM_BASE = 23'h600000
) (
    input             clk,
    input             reset,
    input             active,
    input             cram_rd,
    input             cram_wr,
    input      [19:0] cram_addr,
    input      [15:0] cram_wdata,
    output reg [15:0] cram_rdata,
    output            cram_busy,

    output            mem_req,
    output reg        mem_we,
    output     [20:0] mem_addr,
    output     [31:0] mem_wdata,
    output      [3:0] mem_be,
    input             mem_ack,
    input      [31:0] mem_rdata,
    input             mem_rvalid
);
    typedef enum logic [1:0] {IDLE, REQUEST, READING} phase_t;
    phase_t phase;
    reg [16:1] addr;
    reg [15:0] data;
    wire start = active && (cram_rd || cram_wr);
    wire valid_addr = !cram_addr[0] && cram_addr[19:17] == 3'd0;

    assign cram_busy = start || phase != IDLE;
    assign mem_req = phase == REQUEST;
    assign mem_addr = CRAM_BASE[22:2] | {6'd0, addr[16:2]};
    assign mem_wdata = {data, data};
    assign mem_be = addr[1] ? 4'b1100 : 4'b0011;

    always @(posedge clk) begin
        if (reset) begin
            phase <= IDLE;
            cram_rdata <= 0;
        end else begin
            case (phase)
                IDLE: if (start) begin
                    if (valid_addr) begin
                        addr <= cram_addr[16:1];
                        data <= cram_wdata;
                        mem_we <= cram_wr;
                        phase <= REQUEST;
                    end else cram_rdata <= 0;
                end
                REQUEST: if (mem_ack) begin
                    if (mem_we) phase <= IDLE;
                    else phase <= READING;
                end
                READING: if (mem_rvalid) begin
                    cram_rdata <= addr[1] ? mem_rdata[31:16] : mem_rdata[15:0];
                    phase <= IDLE;
                end
                default: phase <= IDLE;
            endcase
        end
    end
endmodule
