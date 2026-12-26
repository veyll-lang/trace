use anyhow::Result;
use clap::Parser;
use std::io::{BufReader, BufWriter};
use std::net::TcpListener;
use trace_dap::DapServer;

#[derive(Debug, Parser)]
#[command(
    name = "veyl-trace-dap",
    about = "Veyll Trace Debug Adapter Protocol server"
)]
struct Args {
    /// Run over stdio (default).
    #[arg(long, default_value_t = true)]
    stdio: bool,

    /// Listen on 127.0.0.1:<PORT> instead of stdio.
    #[arg(long)]
    port: Option<u16>,
}

fn main() -> Result<()> {
    let args = Args::parse();
    if let Some(port) = args.port {
        let listener = TcpListener::bind(("127.0.0.1", port))?;
        eprintln!("veyl-trace-dap listening on 127.0.0.1:{port}");
        let (stream, _) = listener.accept()?;
        let reader = BufReader::new(stream.try_clone()?);
        let writer = BufWriter::new(stream);
        let mut server = DapServer::new();
        server.run(reader, writer)?;
    } else if args.stdio {
        let stdin = std::io::stdin();
        let stdout = std::io::stdout();
        let reader = BufReader::new(stdin.lock());
        let writer = BufWriter::new(stdout.lock());
        let mut server = DapServer::new();
        server.run(reader, writer)?;
    }
    Ok(())
}
