// GPU time per frame, for the `?fps` overlay. Adapted from the measuring code in
// c4us4l1ty/odderon's renderer, which learned these the hard way:
//  - gl.finish() times the display on phones, not the renderer, so only a timer query will do;
//  - one query in flight at a time, read on a later frame and never waited on;
//  - a reading taken while the GPU clock was disjoint is thrown away.

const TIME_ELAPSED = 0x88bf; // TIME_ELAPSED_EXT
const DISJOINT = 0x8fbb; // GPU_DISJOINT_EXT
const KEEP = 30;

export class GpuTimer {
  /** False on browsers that do not expose the timer (common on Android). */
  readonly supported: boolean;
  private query: WebGLQuery | null = null;
  private open = false;
  private samples: number[] = [];

  constructor(private gl: WebGL2RenderingContext) {
    this.supported = !!gl.getExtension('EXT_disjoint_timer_query_webgl2');
  }

  /** Call before a frame's draw calls; does nothing while a reading is still pending. */
  begin(): void {
    if (!this.supported) return;
    const gl = this.gl;
    if (this.query) {
      if (!gl.getQueryParameter(this.query, gl.QUERY_RESULT_AVAILABLE)) return;
      if (!gl.getParameter(DISJOINT)) {
        this.samples.push((gl.getQueryParameter(this.query, gl.QUERY_RESULT) as number) / 1e6);
        if (this.samples.length > KEEP) this.samples.shift();
      }
      gl.deleteQuery(this.query);
    }
    this.query = gl.createQuery();
    gl.beginQuery(TIME_ELAPSED, this.query!);
    this.open = true;
  }

  /** Call after the frame's last draw call. */
  end(): void {
    if (!this.open) return;
    this.gl.endQuery(TIME_ELAPSED);
    this.open = false;
  }

  /** Median of the recent readings, in ms, or null if there are none yet. */
  median(): number | null {
    if (this.samples.length === 0) return null;
    return [...this.samples].sort((a, b) => a - b)[this.samples.length >> 1];
  }
}
