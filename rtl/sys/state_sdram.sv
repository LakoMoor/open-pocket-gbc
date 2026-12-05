// Convert a Game Boy snapshot request to two SDRAM words, low word first.
// The core uses absolute 32-bit word addresses with 64-bit aligned requests.
module state_sdram (
    input             clk,
    input             reset,
    input             state_ena,
    input             state_rnw,
    input      [25:0] state_addr,
    input      [63:0] state_wdata,
    input       [7:0] state_be,
    output reg [63:0] state_rdata,
    output reg        state_done,

    output            mem_req,
    output            mem_we,
    output     [20:0] mem_addr,
    output     [31:0] mem_wdata,
    output      [3:0] mem_be,
    input             mem_ack,
    input      [31:0] mem_rdata,
    input             mem_rvalid
);
    // Reserve 0x640000 through 0x6fffff, between the cartridge/movie
    // scratch space and the framebuffer. Reject rather than truncate addresses.
    localparam [25:0] STATE_FIRST = 26'h190000;
    localparam [25:0] STATE_END   = 26'h1c0000;
    wire valid_addr = state_addr >= STATE_FIRST && state_addr < STATE_END && !state_addr[0];

    typedef enum logic [1:0] {IDLE, REQUEST, READING} phase_t;
    phase_t phase;
    reg high_word, write_request;
    reg [20:1] base_addr;
    reg [63:0] write_data;
    reg [7:0] byte_enable;

    assign mem_req   = phase == REQUEST;
    assign mem_we    = write_request;
    assign mem_addr  = {base_addr, high_word};
    assign mem_wdata = high_word ? write_data[63:32] : write_data[31:0];
    assign mem_be    = high_word ? byte_enable[7:4] : byte_enable[3:0];

    always @(posedge clk) begin
        state_done <= 0;
        if (reset) begin
            phase <= IDLE;
            state_rdata <= 0;
        end else begin
            case (phase)
                IDLE: if (state_ena) begin
                    if (valid_addr) begin
                        base_addr <= state_addr[20:1];
                        write_request <= !state_rnw;
                        write_data <= state_wdata;
                        byte_enable <= state_be;
                        high_word <= 0;
                        phase <= REQUEST;
                    end else begin
                        state_rdata <= 0;
                        state_done <= 1;
                    end
                end
                REQUEST: if (mem_ack) begin
                    if (!write_request) phase <= READING;
                    else if (!high_word) high_word <= 1;
                    else begin
                        phase <= IDLE;
                        state_done <= 1;
                    end
                end
                READING: if (mem_rvalid) begin
                    if (high_word) begin
                        state_rdata[63:32] <= mem_rdata;
                        phase <= IDLE;
                        state_done <= 1;
                    end else begin
                        state_rdata[31:0] <= mem_rdata;
                        high_word <= 1;
                        phase <= REQUEST;
                    end
                end
                default: phase <= IDLE;
            endcase
        end
    end
endmodule
