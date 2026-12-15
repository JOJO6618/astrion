import { ASTA_SHADERS } from './shaders';

const MAX_PROGRAMS = 4;
const UNIFORMS = [
  'uView',
  'uCamPos',
  'uCamFwd',
  'uCamRight',
  'uCamUp',
  'uTanHalf',
  'uPxPerUnit',
  'uBodyRot',
  'uBodyPos',
  'uBodyScl',
  'uMini',
  'uMiniK',
  'uMiniFace',
  'uGly',
  'uFace',
  'uP',
  'uMat',
  'uBodyCol',
  'uEyeCol',
  'uBlushCol',
  'uAccCol',
  'uBgCol',
  'uShadow',
  'uFloorY',
  'uFlash',
  'uSeam'
] as const;

type Uniforms = Record<(typeof UNIFORMS)[number], WebGLUniformLocation | null>;
type Program = { program: WebGLProgram; uniforms: Uniforms };

async function link(gl: WebGL2RenderingContext, prop: number): Promise<Program> {
  const parallel = gl.getExtension('KHR_parallel_shader_compile');
  const program = gl.createProgram();
  if (!program) throw new Error('Asta could not allocate a WebGL program');
  const shaders: WebGLShader[] = [];
  function attach(type: number, source: string) {
    const shader = gl.createShader(type);
    if (!shader) throw new Error('Asta could not allocate a shader');
    shaders.push(shader);
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    gl.attachShader(program, shader);
  }
  try {
    attach(gl.VERTEX_SHADER, ASTA_SHADERS.VS);
    attach(gl.FRAGMENT_SHADER, ASTA_SHADERS.fragmentForProp(prop));
    gl.bindAttribLocation(program, 0, 'aPos');
    gl.linkProgram(program);
    if (parallel) {
      const deadline = performance.now() + 20_000;
      while (!gl.getProgramParameter(program, parallel.COMPLETION_STATUS_KHR)) {
        if (gl.isContextLost()) throw new Error('Asta WebGL context lost during linking');
        if (performance.now() >= deadline)
          throw new Error(`Asta shader link timed out (prop ${prop})`);
        await new Promise((resolve) => setTimeout(resolve, 40));
      }
    }
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
      const logs = [gl.getProgramInfoLog(program), ...shaders.map((s) => gl.getShaderInfoLog(s))];
      throw new Error(`Asta shader link failed (prop ${prop}) ${logs.filter(Boolean).join('\n')}`);
    }
    const uniforms = {} as Uniforms;
    for (const name of UNIFORMS) uniforms[name] = gl.getUniformLocation(program, name);
    return { program, uniforms };
  } catch (error) {
    gl.deleteProgram(program);
    throw error;
  } finally {
    for (const shader of shaders) gl.deleteShader(shader);
  }
}

export function createProgramCache(gl: WebGL2RenderingContext) {
  const ready = new Map<number, Program>();
  const pending = new Map<number, Promise<Program>>();

  // Share cold links across ports. A cached actor can keep drawing while another links.
  return async function drawWithProp(prop: number, draw: (uniforms: Uniforms) => ImageBitmap) {
    let entry = ready.get(prop);
    if (!entry) {
      let request = pending.get(prop);
      if (!request) {
        request = link(gl, prop);
        pending.set(prop, request);
      }
      try {
        entry = await request;
      } finally {
        pending.delete(prop);
      }
    }
    if (gl.isContextLost()) throw new Error('Asta WebGL context lost');
    ready.delete(prop);
    ready.set(prop, entry);
    if (ready.size > MAX_PROGRAMS) {
      const oldest = ready.entries().next().value!;
      ready.delete(oldest[0]);
      gl.deleteProgram(oldest[1].program);
    }
    // No await between binding and bitmap transfer on the shared canvas.
    gl.useProgram(entry.program);
    return draw(entry.uniforms);
  };
}
