"""Disposable first-use tests only. This never issues public trust records."""
from pathlib import Path
import hashlib
import json
import os
import shutil
import subprocess
import tarfile
import time

HERE = Path(__file__).resolve().parent
TOOLS = ("qlirgo", "qlidoc", "qlifmt", "qlilint")
VERSION = "0.3.2"


def sha(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def identity(path):
    with path.open("rb") as stream:
        return dict(bytes=path.stat().st_size, sha256="sha256:" + hashlib.file_digest(stream, "sha256").hexdigest())


def verify(condition, message):
    if not condition:
        raise RuntimeError(message)


def download(url, path, expected):
    subprocess.run(["curl", "--disable", "-fsSL", "--proto", "=https", "--retry", "3",
                    "--output", path, url], check=True)
    verify(identity(path)["sha256"] == "sha256:" + expected, f"Unexpected digest for {path.name}")


def upstream(work, target, archive, hashes):
    root = work / "upstream"
    (root / "bin").mkdir(parents=True)
    if target.endswith("darwin"):
        expanded = work / "expanded"
        subprocess.run(["pkgutil", "--expand-full", archive, expanded], check=True)
        for name in hashes:
            file, = expanded.rglob("bin/" + name)
            verify(file.is_file() and not file.is_symlink(), "Expected a regular native executable")
            shutil.copyfile(file, root / "bin" / name)
    else:
        with tarfile.open(archive) as reader:
            for name in hashes:
                member, = [i for i in reader if i.name == f"qleisli-0.3.2-{target}/bin/{name}"]
                verify(member.isfile(), "Expected a regular native executable")
                with reader.extractfile(member) as src, (root / "bin" / name).open("xb") as dest:
                    shutil.copyfileobj(src, dest)
    for name, expected in hashes.items():
        exe = root / "bin" / name
        verify(identity(exe)["sha256"] == "sha256:" + expected, "Native executable digest mismatch")
        exe.chmod(0o755)
        if target.endswith("darwin"):
            subprocess.run(["codesign", "--verify", "--strict", exe], check=True)
    return root


def run_cli(bin_dir, command, cwd, env, expect=0):
    result = subprocess.run([bin_dir / "qlirgo", *command, "--format=json"],
                            capture_output=True, cwd=cwd, env=env)
    verify(result.returncode == expect, f"{command} failed {result.stdout[:420]} {result.stderr[:160]}")
    return json.loads(result.stdout)


def smoke(work, bin_dir, checker=None):
    work.mkdir()
    env = dict(PATH=str(work), HOME=str(work), TMPDIR=str(work))
    if checker:
        env["QLEISLI_KERNEL"] = str(checker)
    doctor = run_cli(bin_dir, ["doctor"], work, env)
    run_cli(bin_dir, ["new", "first"], work, env)
    qrate = work / "first"
    verify(any(f.read_bytes().strip() for f in (qrate / "src").rglob("*.qli")), "Empty qrate")
    checked = run_cli(bin_dir, ["check"], qrate, env)
    result = {}
    for name, item in (("doctor", doctor), ("check", checked)):
        verify(item["outcome"] == "ok", f"Unexpected {name} outcome {item['outcome']}")
        if checker is None:
            observed = item["result"]["qualification"]
            verify(observed["route"] == "crates_io" and observed["native_requests"] > 0, "No registry probe")
            result[name] = {k: observed[k] for k in ("route", "native_requests", "checker_sha256")}
        else:
            result[name] = item["outcome"]
    return result


def exercise_registry(work, target, upstream_root, assets, bin_dir, fixture):
    # Use only the private installation for this job. No record is retained.
    host = json.loads((HERE / "hosts.json").read_bytes())[target][0]
    run = work / "test-records"
    run.mkdir()
    env = dict(PATH=str(run), HOME=str(run), TMPDIR=str(run))
    refusal = run_cli(bin_dir, ["doctor"], run, env, expect=1)
    verify(refusal["diagnostics"][0]["id"] == "pair_qualification", "Expected missing record rejection")
    compatibility = (HERE / "compatibility.json").read_bytes()
    verify(sha(compatibility) == "sha256:0dc4b115ad025b3d38691d4e7b858670091c8259041b954fb4264edf1760d589",
           "Wrong compatibility declaration")
    (run / "compatibility.json").write_bytes(compatibility)
    now = int(time.time())
    common = dict(schema=1, route="crates_io", target=target, companion_target=target,
                  issued_at=now-1, expires_at=now+3600)
    files = {n: identity(bin_dir / n) for n in TOOLS}
    files.update(qleisli=identity(upstream_root / "bin/qleisli"), kernel=identity(upstream_root / "bin/qleisli-kernel"))
    payloads = dict(zip(["upstream_asset", "companion_asset", "support_crate"], map(identity, assets)))
    encoded = json.dumps([files, payloads], sort_keys=True).encode()
    ids = {k + "_id": sha(b"disposable-test-only/" + k.encode() + encoded)
           for k in ("public", "candidate", "pair")}
    snapshot = dict(**common, **ids, **payloads, executables=files, os_abi=host, product_version=VERSION,
                    profile="finite-v0", edition="2026", qrate_schema=2, compatibility_id=sha(compatibility),
                    std_content_id="sha256:fb785dea210d853e0f2facc9fb54f328edd666d62657a03df46468ad81dd055f")
    records = [json.dumps(snapshot).encode(), json.dumps(dict(**common, revoked=[])).encode()]
    for name, content in zip(("snapshot.json", "revocations.json"), records):
        (run / name).write_bytes(content)
    (bin_dir.parent / "share").mkdir(exist_ok=True)
    subprocess.run([fixture, str(now), host, *map(sha, records), *assets, upstream_root, bin_dir, target],
                   cwd=run, check=True, stdout=subprocess.DEVNULL)
    result = smoke(work / "tracked", bin_dir)
    for value in result.values():
        verify(value["checker_sha256"] == files["kernel"]["sha256"], "Selected a different checker")
    return result


def native_checker(work, source, target):
    import platform
    import runpy

    matrix = runpy.run_path(str(source / ".github/actions/release-kernel/prepare.py"))["HOSTS"]
    native, package_digest, kernel = matrix[platform.system(), platform.machine()]
    verify(target == native, "Host mismatch")
    suffix = ".pkg" if target.endswith("darwin") else ".tar.gz"
    package = work / f"qleisli-{VERSION}-{target}{suffix}"
    url = "https://github.com/MGYamada/Qleisli/releases/download/v" + VERSION
    download(f"{url}/{package.name}", package, package_digest)
    hashes = {"qleisli": json.loads((HERE / "hosts.json").read_bytes())[target][1],
              "qleisli-kernel": kernel}
    return package, upstream(work, target, package, hashes)


def github_install(work, source, target, checker):
    import distribution

    bundle_target = target.replace("-linux-gnu", "-linux-musl")
    url = "https://github.com/MGYamada/qlirgo/releases/download/v" + VERSION
    checksums = work / "SHA256SUMS"
    download(f"{url}/SHA256SUMS", checksums, "80aa2bbd9840a41ef4c628ec6d62c379770421fc5d00b25715c5c733152aeb12")
    table = {line.split()[1]: line.split()[0] for line in checksums.read_text().splitlines()}
    installer = work / "install.sh"
    bundle = work / (distribution.bundle_name(bundle_target) + ".tar.gz")
    for asset in (installer, bundle):
        download(f"{url}/{asset.name}", asset, table[asset.name])
    verify(installer.read_bytes() == (source / "install.sh").read_bytes(), "Installer mismatch")
    expected = distribution.archive_files(source, bundle, bundle_target)
    prefix = work / "prebuilt-prefix"
    env = dict(HOME=str(work / "home"), TMPDIR=str(work / "tmp"), PATH=os.defpath)
    subprocess.run(["sh", installer, "--version", VERSION, "--prefix", prefix],
                   check=True, cwd=work, env=env, stdout=subprocess.DEVNULL)
    for name in TOOLS:
        path = prefix / "bin" / name
        verify(path.resolve(strict=True).is_relative_to(prefix), "Tool outside the private prefix")
        verify(path.read_bytes() == expected["bin/" + name], "Installed bytes do not match " + name)
    return dict(archive=identity(bundle), target=bundle_target, installer=identity(installer),
                mode="explicit_checker", commands=smoke(work / "prebuilt", prefix / "bin", checker))


def build_fixture(work, manifest, target):
    from verify_published_registry import cargo_toolchain

    cargo, rustc = cargo_toolchain()
    env = dict(HOME=str(work / "home"), CARGO_HOME=str(work / "cargo"), RUSTC=str(rustc),
               PATH=os.pathsep.join((str(cargo.parent), os.defpath)), TMPDIR=str(work / "tmp"), LC_ALL="C")
    out = work / "fixture-build"
    subprocess.run([cargo, "build", "--lib", "--frozen", "--target", target,
                    "--target-dir", out, "--manifest-path", manifest], check=True, cwd=work, env=env)
    lib = out / target / "debug"
    fixture = work / "provision"
    subprocess.run([rustc, "--edition=2024", HERE / "provision.rs", "-o", fixture,
                    "--extern", f"qlirgo_tools={lib}/libqlirgo_tools.rlib",
                    "-L", f"dependency={lib}/deps", "-L", f"dependency={out}/debug/deps"], check=True, cwd=work, env=env)
    return fixture


def main():
    import sys
    import tempfile

    source = HERE.parents[2]
    sys.path.insert(0, str(source / "scripts"))
    import verify_published_registry as registry

    target = os.environ["TARGET"]
    output = Path(os.environ["RUNNER_TEMP"])
    verify(not os.environ.get("PREVIOUS_VERSION"), "Expected an exact version")
    with tempfile.TemporaryDirectory(dir=Path.home(), prefix="qlirgo-public-check-") as tmp:
        work = Path(tmp).resolve()
        report = registry.verify(work, target, os.environ["QLIRGO_COMMIT"],
                                 os.environ["QLIRGO_SHA256"], os.environ["SUPPORT_SHA256"])
        report["producer"] = dict(workflow_ref=os.environ["GITHUB_WORKFLOW_REF"],
                                  workflow_sha=os.environ["GITHUB_WORKFLOW_SHA"],
                                  run_id=int(os.environ["GITHUB_RUN_ID"]),
                                  attempt=int(os.environ["GITHUB_RUN_ATTEMPT"]))
        archive, unpacked = registry.cached_qlirgo(work / "cargo")
        support = archive.parent / f"qleisli-tooling-{VERSION}.crate"
        bin_dir = work / "installed/bin"
        handoff = output / "qlirgo-published-registry.tar"
        report["handoff"] = registry.retain_handoff(handoff, report, archive.parent, bin_dir)
        (output / "qlirgo-published-registry.json").write_text(json.dumps(report, indent=2) + "\n")
        package, root = native_checker(work, source, target)
        fixture = build_fixture(work, unpacked / "Cargo.toml", target)
        registry_checks = exercise_registry(work, target, root, [package, archive, support], bin_dir, fixture)
        prebuilt = github_install(work, source, target, root / "bin/qleisli-kernel")
        evidence = dict(target=target, upstream=identity(package), github=prebuilt,
                        registry=dict(mode="disposable_test_records_only", missing_records="rejected",
                                      commands=registry_checks), production_records_issued=False)
        summary = json.dumps(evidence, indent=2) + "\n"
        (output / "qlirgo-public-smoke.json").write_text(summary)
        print(summary)


if __name__ == "__main__":
    main()
