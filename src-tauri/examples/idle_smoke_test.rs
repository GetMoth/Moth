// Prints which idle backend this session gets and a few idle readings.
fn main() {
    let monitor = moth_lib::idle::IdleMonitor::start();
    println!("idle backend: {}", monitor.describe());
    for _ in 0..3 {
        println!("idle seconds: {:?}", monitor.idle_secs());
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}
