//! Instruction counts of micro-benchmark modules, with the interpreter and metering PhotoCraft
//! uses (`--bench module.wasm`): what each math primitive costs in the plug-in. Whole plug-ins are
//! measured by `photocraft_neoset::measure`.

use wasmi::{Config, Engine, Linker, Module, Store};

const PLENTY: u64 = 1 << 50;

fn instance(engine: &Engine, module: &Module) -> Result<(Store<()>, wasmi::Instance), String> {
    let mut store = Store::new(engine, ());
    store.set_fuel(PLENTY).map_err(|e| e.to_string())?;
    let instance = Linker::<()>::new(engine).instantiate_and_start(&mut store, module).map_err(|e| e.to_string())?;
    Ok((store, instance))
}

fn spent(store: &Store<()>) -> Result<u64, String> {
    Ok(PLENTY - store.get_fuel().map_err(|e| e.to_string())?)
}

/// Instructions per call of each `name(n: i32) -> f32` export of a micro-benchmark module.
pub fn bench(path: &str) -> std::process::ExitCode {
    let run = || -> Result<(), String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        let module = Module::new(&engine, &bytes[..]).map_err(|e| e.to_string())?;
        let names: Vec<String> = module.exports().filter(|e| e.ty().func().is_some()).map(|e| e.name().to_owned()).collect();
        for name in names {
            let (mut store, inst) = instance(&engine, &module)?;
            let Ok(f) = inst.get_typed_func::<i32, f32>(&store, &name) else { continue };
            let mut at = |n: i32| -> Result<u64, String> {
                let before = spent(&store)?;
                f.call(&mut store, n).map_err(|e| e.to_string())?;
                Ok(spent(&store)? - before)
            };
            let (a, b) = (at(1000)?, at(11_000)?);
            println!("{name:<14} {:>8.1} per call", (b - a) as f64 / 10_000.0);
        }
        Ok(())
    };
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}
