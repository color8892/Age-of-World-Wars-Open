// Shared directional heightfield occlusion. Engine rule: 16 x 4-map-pixel
// key-light steps; terrain casts/receives, objects receive; no object shadowmap.
fn heightfield_shadow(hm:texture_2d<f32>,size:vec2<f32>,origin:vec3<f32>,light:vec3<f32>)->f32 {
 let direction=normalize(light);let horizontal=max(length(direction.xz),0.0001);
 let delta=direction.xz/horizontal;let rise=direction.y/horizontal;
 let width=i32(size.x);let height=i32(size.y);
 for(var i:u32=1u;i<=16u;i=i+1u){
  let distance=f32(i)*4.0;let p=origin.xz+delta*distance;
  let x=((i32(floor(p.x))%width)+width)%width;let y=clamp(i32(floor(p.y)),0,height-1);
  let terrain=textureLoad(hm,vec2<i32>(x,y),0).r*25.5;
  if(terrain>origin.y+rise*distance+0.15){return 0.45;}
 }
 return 1.0;
}
