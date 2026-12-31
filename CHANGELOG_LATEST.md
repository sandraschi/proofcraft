# ProofCraft v0.3.0

## What is new

- New: Lean Editor tab. Open, edit and save a Lean file, with the goal at the cursor and messages from Lean as you type. The editor does not audit proofs yet and says so.
- Fixed: a Lean check was reported as rejected when Lean could not read its own library on a very busy computer. It is repeated now, and otherwise the result says so.
- Fixed: number-system letters and some arrows showed as empty boxes.
- Fixed: The text is readable whether Windows uses light or dark mode. Before, headings could be pale on white.
- Fixed: The programs start on a Windows without the Visual C++ runtime. Before, they needed `VCRUNTIME140.dll` and did not start on a fresh Windows.
- Fixed: No black console window beside the app.

## Downloads (Windows x64)

- `proofcraft-0.3.0-setup.exe`: installer for your user account, no admin rights needed.
- `proofcraft-app.exe`: the desktop window.
- `proofcraft-mcp.exe`: command line and MCP server.
- `SHA256SUMS.txt`: checksums.

The files are not code-signed. If Windows SmartScreen warns, choose More info > Run anyway.
