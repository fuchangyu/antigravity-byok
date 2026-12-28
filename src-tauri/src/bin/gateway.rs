use antigravity_byok_lib::gateway;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (port, handle) = gateway::start_gateway(None).await?;
    println!("\n  antigravity-byok 已启动 (Rust)");
    println!("  管理控制台:  http://127.0.0.1:{}/", port);
    println!("  Cloud Code:  http://127.0.0.1:{}/v1internal:*", port);
    println!("  仅监听 127.0.0.1，本地模型网关\n");
    handle.await?;
    Ok(())
}
