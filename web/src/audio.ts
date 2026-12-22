// Procedural sound effects via WebAudio — synthesized noise+tone recipes per
// material family, zero audio assets. Initialised lazily on the first user
// gesture (the enter button) per autoplay policies.

type Category = 'stone' | 'wood' | 'dirt' | 'glass' | 'leaves' | 'ice' | 'generic';

function category(id: number): Category {
  switch (id) {
    case 6: case 11: return 'wood';
    case 1: case 8: case 9: case 10: case 12: case 13: case 20: return 'stone';
    case 14: return 'glass';
    case 7: case 21: case 22: case 23: case 24: return 'leaves';
    case 15: case 26: return 'ice';
    case 2: case 3: case 4: case 19: return 'dirt';
    default: return 'generic';
  }
}

export class Sfx {
  muted = false;
  private ctx: AudioContext | null = null;
  private master: GainNode | null = null;
  private noiseBuf: AudioBuffer | null = null;
  private lastPlay = new Map<string, number>();

  init(): void {
    if (this.ctx) { void this.ctx.resume(); return; }
    try {
      const AC = window.AudioContext || (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
      this.ctx = new AC();
      this.master = this.ctx.createGain();
      this.master.gain.value = this.muted ? 0 : 0.45;
      this.master.connect(this.ctx.destination);
      const len = this.ctx.sampleRate;
      this.noiseBuf = this.ctx.createBuffer(1, len, this.ctx.sampleRate);
      const data = this.noiseBuf.getChannelData(0);
      for (let i = 0; i < len; i++) data[i] = Math.random() * 2 - 1;
    } catch {
      this.ctx = null;
    }
  }

  setMuted(m: boolean): void {
    this.muted = m;
    if (this.master && this.ctx) this.master.gain.setValueAtTime(m ? 0 : 0.45, this.ctx.currentTime);
  }

  private throttle(name: string, ms: number): boolean {
    const now = performance.now();
    const last = this.lastPlay.get(name) ?? -Infinity;
    if (now - last < ms) return false;
    this.lastPlay.set(name, now);
    return true;
  }

  private noiseHit(freq: number, kind: BiquadFilterType, dur: number, gain: number, sweepTo?: number, q = 0.9): void {
    if (!this.ctx || !this.master || !this.noiseBuf) return;
    const t = this.ctx.currentTime;
    const src = this.ctx.createBufferSource();
    src.buffer = this.noiseBuf;
    src.loop = true;
    const f = this.ctx.createBiquadFilter();
    f.type = kind;
    f.frequency.setValueAtTime(freq, t);
    if (sweepTo) f.frequency.exponentialRampToValueAtTime(Math.max(30, sweepTo), t + dur);
    f.Q.value = q;
    const g = this.ctx.createGain();
    g.gain.setValueAtTime(gain, t);
    g.gain.exponentialRampToValueAtTime(0.001, t + dur);
    src.connect(f); f.connect(g); g.connect(this.master);
    src.start(t, Math.random() * 0.5);
    src.stop(t + dur + 0.02);
  }

  private tone(freq: number, dur: number, gain: number, type: OscillatorType = 'sine', slideTo?: number): void {
    if (!this.ctx || !this.master) return;
    const t = this.ctx.currentTime;
    const o = this.ctx.createOscillator();
    o.type = type;
    o.frequency.setValueAtTime(freq, t);
    if (slideTo) o.frequency.exponentialRampToValueAtTime(Math.max(20, slideTo), t + dur);
    const g = this.ctx.createGain();
    g.gain.setValueAtTime(gain, t);
    g.gain.exponentialRampToValueAtTime(0.001, t + dur);
    o.connect(g); g.connect(this.master);
    o.start(t);
    o.stop(t + dur + 0.02);
  }

  breakBlock(id: number): void {
    if (!this.ctx || this.muted || !this.throttle('break', 50)) return;
    switch (category(id)) {
      case 'stone':
        this.noiseHit(750, 'lowpass', 0.18, 0.5);
        this.tone(115, 0.12, 0.22, 'triangle', 55);
        break;
      case 'wood':
        this.noiseHit(950, 'bandpass', 0.12, 0.5, undefined, 1.2);
        this.tone(195, 0.1, 0.28, 'triangle', 120);
        break;
      case 'glass':
        this.noiseHit(3200, 'highpass', 0.2, 0.28);
        this.tone(4200, 0.14, 0.07);
        this.tone(5600, 0.1, 0.05);
        break;
      case 'leaves':
        this.noiseHit(1700, 'bandpass', 0.2, 0.16, 900, 0.7);
        break;
      case 'ice':
        this.noiseHit(2300, 'bandpass', 0.16, 0.32, undefined, 2);
        this.tone(860, 0.14, 0.1);
        break;
      case 'dirt':
        this.noiseHit(430, 'lowpass', 0.16, 0.38);
        break;
      default:
        this.noiseHit(600, 'lowpass', 0.14, 0.4);
    }
  }

  placeBlock(id: number): void {
    if (!this.ctx || this.muted || !this.throttle('place', 50)) return;
    const cat = category(id);
    if (cat === 'wood' || cat === 'stone') {
      this.noiseHit(cat === 'wood' ? 800 : 650, 'bandpass', 0.07, 0.3, undefined, 1.1);
      this.tone(cat === 'wood' ? 170 : 130, 0.07, 0.18, 'triangle', 90);
    } else if (cat === 'glass') {
      this.tone(3600, 0.1, 0.06);
    } else {
      this.noiseHit(450, 'lowpass', 0.08, 0.24);
    }
  }

  step(id: number): void {
    if (!this.ctx || this.muted || !this.throttle('step', 120)) return;
    const cat = category(id);
    const freq = cat === 'stone' ? 600 : cat === 'wood' ? 520 : cat === 'leaves' ? 1500 : 380;
    this.noiseHit(freq, cat === 'leaves' ? 'bandpass' : 'lowpass', 0.055, cat === 'leaves' ? 0.07 : 0.1);
  }

  splash(): void {
    if (!this.ctx || this.muted || !this.throttle('splash', 300)) return;
    this.noiseHit(480, 'bandpass', 0.3, 0.4, 1400, 0.8);
  }

  thud(): void {
    if (!this.ctx || this.muted || !this.throttle('thud', 200)) return;
    this.tone(72, 0.16, 0.4, 'sine', 38);
    this.noiseHit(280, 'lowpass', 0.1, 0.22);
  }
}
