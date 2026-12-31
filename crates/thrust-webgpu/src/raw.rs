use js_sys::{Array, Object, Reflect};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[derive(Clone)]
    pub type Gpu;
    #[wasm_bindgen(method, getter)]
    pub fn queue(this: &Gpu) -> Queue;
    #[wasm_bindgen(method, getter)]
    pub fn limits(this: &Gpu) -> Object;
    #[wasm_bindgen(method, getter)]
    pub fn features(this: &Gpu) -> js_sys::Set;
    #[wasm_bindgen(method, js_name = createBuffer)]
    pub fn create_buffer(this: &Gpu, desc: &Object) -> RawBuffer;
    #[wasm_bindgen(method, js_name = createTexture)]
    pub fn create_texture(this: &Gpu, desc: &Object) -> RawTexture;
    #[wasm_bindgen(method, js_name = createSampler)]
    pub fn create_sampler(this: &Gpu, desc: &Object) -> JsValue;
    #[wasm_bindgen(method, js_name = createShaderModule)]
    pub fn create_shader_module(this: &Gpu, desc: &Object) -> JsValue;
    #[wasm_bindgen(method, js_name = createBindGroupLayout)]
    pub fn create_bind_group_layout(this: &Gpu, desc: &Object) -> JsValue;
    #[wasm_bindgen(method, js_name = createPipelineLayout)]
    pub fn create_pipeline_layout(this: &Gpu, desc: &Object) -> JsValue;
    #[wasm_bindgen(method, js_name = createBindGroup)]
    pub fn create_bind_group(this: &Gpu, desc: &Object) -> Group;
    #[wasm_bindgen(method, js_name = createRenderPipeline)]
    pub fn create_render_pipeline(this: &Gpu, desc: &Object) -> Pipeline;
    #[wasm_bindgen(method, js_name = createQuerySet)]
    pub fn create_query_set(this: &Gpu, desc: &Object) -> JsValue;
    #[wasm_bindgen(method, js_name = createCommandEncoder)]
    pub fn create_command_encoder(this: &Gpu) -> Recorder;

    pub type Queue;
    #[wasm_bindgen(method, js_name = writeBuffer)]
    pub fn write_buffer(this: &Queue, buffer: &RawBuffer, offset: f64, data: &[u8]);
    #[wasm_bindgen(method, js_name = writeTexture)]
    pub fn write_texture(this: &Queue, place: &Object, data: &[u8], layout: &Object, size: &Array);
    #[wasm_bindgen(method)]
    pub fn submit(this: &Queue, list: &Array);

    pub type Screen;
    #[wasm_bindgen(method)]
    pub fn configure(this: &Screen, desc: &Object);
    #[wasm_bindgen(method, js_name = getCurrentTexture)]
    pub fn current(this: &Screen) -> RawTexture;

    #[derive(Clone)]
    pub type RawBuffer;
    #[wasm_bindgen(method)]
    pub fn destroy(this: &RawBuffer);
    #[wasm_bindgen(method, js_name = mapAsync)]
    pub fn map_async(this: &RawBuffer, mode: u32) -> js_sys::Promise;
    #[wasm_bindgen(method, js_name = getMappedRange)]
    pub fn mapped(this: &RawBuffer) -> js_sys::ArrayBuffer;
    #[wasm_bindgen(method)]
    pub fn unmap(this: &RawBuffer);

    #[derive(Clone)]
    pub type RawTexture;
    #[wasm_bindgen(method, js_name = createView)]
    pub fn view(this: &RawTexture, desc: &Object) -> JsValue;
    #[wasm_bindgen(method, js_name = destroy)]
    pub fn destroy_texture(this: &RawTexture);

    pub type Group;
    #[derive(Clone)]
    pub type Pipeline;

    pub type Recorder;
    #[wasm_bindgen(method, js_name = beginRenderPass)]
    pub fn begin_render_pass(this: &Recorder, desc: &Object) -> Pass;
    #[wasm_bindgen(method, js_name = resolveQuerySet)]
    pub fn resolve_query_set(
        this: &Recorder,
        set: &JsValue,
        first: u32,
        count: u32,
        to: &RawBuffer,
        offset: u32,
    );
    #[wasm_bindgen(method, js_name = copyBufferToBuffer)]
    pub fn copy_buffer(this: &Recorder, from: &RawBuffer, start: u32, to: &RawBuffer, offset: u32, size: u32);
    #[wasm_bindgen(method, js_name = copyTextureToTexture)]
    pub fn copy_texture(this: &Recorder, from: &Object, to: &Object, size: &Array);
    #[wasm_bindgen(method)]
    pub fn finish(this: &Recorder) -> JsValue;

    pub type Pass;
    #[wasm_bindgen(method, js_name = setPipeline)]
    pub fn set_pipeline(this: &Pass, pipeline: &Pipeline);
    #[wasm_bindgen(method, js_name = setBindGroup)]
    pub fn set_group(this: &Pass, index: u32, group: &Group);
    #[wasm_bindgen(method, js_name = setBindGroup)]
    pub fn set_group_at(this: &Pass, index: u32, group: &Group, offsets: &[u32], start: u32, count: u32);
    #[wasm_bindgen(method, js_name = setVertexBuffer)]
    pub fn set_vertices(this: &Pass, slot: u32, buffer: &RawBuffer, offset: f64);
    #[wasm_bindgen(method, js_name = setIndexBuffer)]
    pub fn set_indices(this: &Pass, buffer: &RawBuffer, format: &str);
    #[wasm_bindgen(method, js_name = setScissorRect)]
    pub fn set_scissor(this: &Pass, x: u32, y: u32, width: u32, height: u32);
    #[wasm_bindgen(method)]
    pub fn draw(this: &Pass, vertices: u32, instances: u32);
    #[wasm_bindgen(method, js_name = drawIndexed)]
    pub fn draw_indexed(
        this: &Pass,
        indices: u32,
        instances: u32,
        first: u32,
        base: i32,
        first_instance: u32,
    );
    #[wasm_bindgen(method)]
    pub fn end(this: &Pass);
}

pub fn object<const COUNT: usize>(fields: [(&str, JsValue); COUNT]) -> Object {
    let made = Object::new();
    for (name, value) in fields {
        put(&made, name, &value);
    }
    made
}

pub fn put(object: &Object, name: &str, value: &JsValue) {
    let _ = Reflect::set(object, &name.into(), value);
}

pub fn list<T: Into<JsValue>>(values: impl IntoIterator<Item = T>) -> Array {
    values.into_iter().map(Into::into).collect()
}
