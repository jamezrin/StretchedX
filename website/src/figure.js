import * as THREE from 'three'
import { MeshoptDecoder } from 'three/examples/jsm/libs/meshopt_decoder.module.js'
import file from './figure.bin?url'

/** The person at the end of the hall, as scripts/figure.js packed them. */
export async function loadFigure() {
  const answer = await fetch(file)
  if (!answer.ok) throw new Error(`figure.bin: ${answer.status}`)
  const data = await answer.arrayBuffer()
  await MeshoptDecoder.ready
  const head = new DataView(data)
  const [corners, count, split] = [0, 4, 8].map((o) => head.getUint32(o, true))
  const low = [12, 16, 20].map((o) => head.getFloat32(o, true)), size = head.getFloat32(24, true)

  const bytes = new Uint8Array(corners * 12), index = new Uint32Array(count)
  MeshoptDecoder.decodeVertexBuffer(bytes, corners, 12, new Uint8Array(data, 32, split))
  MeshoptDecoder.decodeIndexBuffer(new Uint8Array(index.buffer), count, 4, new Uint8Array(data, 32 + split))

  const view = new DataView(bytes.buffer)
  const position = new Float32Array(corners * 3), normal = new Float32Array(corners * 3), kind = new Float32Array(corners * 3)
  for (let v = 0; v < corners; v++) {
    for (let a = 0; a < 3; a++) {
      position[v * 3 + a] = low[a] + (view.getUint16(v * 12 + a * 2, true) / 65535) * size
      normal[v * 3 + a] = view.getInt8(v * 12 + 8 + a) / 127
    }
    kind.set([bytes[v * 12 + 6], bytes[v * 12 + 7] / 255, bytes[v * 12 + 11] / 255], v * 3)
  }
  const g = new THREE.BufferGeometry()
  g.setAttribute('position', new THREE.BufferAttribute(position, 3))
  g.setAttribute('normal', new THREE.BufferAttribute(normal, 3))
  g.setAttribute('aKind', new THREE.BufferAttribute(kind, 3))
  g.setIndex(new THREE.BufferAttribute(index, 1))
  return g
}
