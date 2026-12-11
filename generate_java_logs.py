#!/usr/bin/env python3
"""
High-speed realistic Java production log generator for testing LogPilot (log_parser.rs).

Features aligned with LogPilot's log_parser.rs:
- Supports both standard Logback/Spring Boot format and bracketed production format (`[ts] [svc] [thread] [TID: ...] [I/W/E] ...`).
- Includes multi-level `Caused by:`, `Suppressed:`, `... N common frames omitted`, `Error` / `Exception`, and pure `ERROR` logs (`ApplicationErrorLog`).
- Includes INFO logs with JSON payloads containing `"status":"ERROR"` to verify `detect_header_level` stops before `{`.
- Includes Trace IDs (`traceId=`, `TID:`, `trace_id=`, `X-Trace-Id=`) and realistic PII samples for sanitizer testing.
- Optimized for large files (100MB in ~1-2s, multi-GB easily).

Usage examples:
    python generate_java_logs.py --size-mb 100
    python generate_java_logs.py --size-mb 1024 --output G:\\BaiduNetdiskDownload\\test_log\\java_test_1gb.log
    python generate_java_logs.py --size-mb 500 --format bracketed --line-ending crlf --bom
"""

from __future__ import annotations

import argparse
import os
import random
import sys
import time
from datetime import datetime, timedelta
from pathlib import Path


def build_exception_scenarios(pkg: str) -> list[tuple[int, str, list[str], str]]:
    """
    Returns weighted exception scenarios: (weight, name, stack_lines, header_msg).
    Weights follow a Pareto-like production distribution.
    """
    return [
        (
            26,
            "NullPointerException@ExpenseAuditService:42",
            [
                "org.springframework.web.util.NestedServletException: Request processing failed",
                "\tat org.springframework.web.servlet.FrameworkServlet.processRequest(FrameworkServlet.java:1014)",
                "\tat org.springframework.web.servlet.FrameworkServlet.doPost(FrameworkServlet.java:909)",
                "\tat javax.servlet.http.HttpServlet.service(HttpServlet.java:681)",
                "\tat org.apache.catalina.core.ApplicationFilterChain.internalDoFilter(ApplicationFilterChain.java:227)",
                "\t... 42 common frames omitted",
                'Caused by: java.lang.NullPointerException: Cannot invoke "java.math.BigDecimal.compareTo(java.math.BigDecimal)" because "budgetLimit" is null',
                f"\tat {pkg}.expense.service.ExpenseAuditService.checkBudget(ExpenseAuditService.java:42)",
                f"\tat {pkg}.expense.service.ExpenseAuditService.auditBill(ExpenseAuditService.java:118)",
                f"\tat {pkg}.expense.controller.ExpenseController.submit(ExpenseController.java:28)",
                "\tat java.base/jdk.internal.reflect.NativeMethodAccessorImpl.invoke0(Native Method)",
                "\t... 38 more",
            ],
            "报销单提交审批失败, billNo=BX2026120500812, userPhone=13812345678",
        ),
        (
            20,
            "SQLIntegrityConstraintViolationException@ReimburseServiceImpl:215",
            [
                "org.springframework.dao.DuplicateKeyException: ",
                "### Error updating database.  Cause: java.sql.SQLIntegrityConstraintViolationException: Duplicate entry 'BX20261205-576697' for key 't_reimburse_bill.uk_bill_agency'",
                "### The error may exist in file [ReimburseMapper.xml]",
                "### SQL: INSERT INTO t_reimburse_bill (bill_no, agency_id, amount, applicant_email) VALUES (?, ?, ?, ?)",
                "### Cause: java.sql.SQLIntegrityConstraintViolationException: Duplicate entry 'BX20261205-576697' for key 't_reimburse_bill.uk_bill_agency'",
                "\tat org.springframework.jdbc.support.SQLErrorCodeSQLExceptionTranslator.doTranslate(SQLErrorCodeSQLExceptionTranslator.java:247)",
                "\tat org.mybatis.spring.MyBatisExceptionTranslator.translateExceptionIfPossible(MyBatisExceptionTranslator.java:92)",
                "Caused by: java.sql.SQLIntegrityConstraintViolationException: Duplicate entry 'BX20261205-576697' for key 't_reimburse_bill.uk_bill_agency'",
                "\tat com.mysql.cj.jdbc.exceptions.SQLError.createSQLException(SQLError.java:117)",
                "\tat com.mysql.cj.jdbc.ClientPreparedStatement.executeInternal(ClientPreparedStatement.java:955)",
                f"\tat {pkg}.expense.dao.ReimburseMapper.insertBill(ReimburseMapper.java:64)",
                f"\tat {pkg}.expense.service.impl.ReimburseServiceImpl.createReimburse(ReimburseServiceImpl.java:215)",
                f"\tat {pkg}.expense.controller.ReimburseController.save(ReimburseController.java:91)",
            ],
            "保存报销单据触发唯一索引冲突, applicant=zhangsan@example.com",
        ),
        (
            16,
            "SocketTimeoutException@BudgetFeignClient:74",
            [
                "feign.RetryableException: Read timed out executing POST http://budget-core-service/api/v2/budget/freeze",
                "\tat feign.FeignException.errorExecuting(FeignException.java:249)",
                "\tat feign.SynchronousMethodHandler.executeAndDecode(SynchronousMethodHandler.java:129)",
                "\tat feign.ReflectiveFeign$FeignInvocationHandler.invoke(ReflectiveFeign.java:108)",
                "Caused by: java.net.SocketTimeoutException: Read timed out",
                "\tat java.base/sun.nio.ch.NioSocketImpl.timedRead(NioSocketImpl.java:283)",
                "\tat java.base/sun.nio.ch.NioSocketImpl.implRead(NioSocketImpl.java:309)",
                f"\tat {pkg}.expense.client.BudgetFeignClient.freezeQuota(BudgetFeignClient.java:74)",
                f"\tat {pkg}.expense.service.impl.BudgetSyncServiceImpl.lockBudget(BudgetSyncServiceImpl.java:132)",
                "\t... 27 common frames omitted",
            ],
            "调用预算核心服务冻结指标超时, host=10.24.18.92:8080",
        ),
        (
            12,
            "FeignInvokeException@BeforeEventAdapterImpl:83",
            [
                f"{pkg}.expense.FeignInvokeException: 劳务费不能重复报销, 身份证号=350102199001011234",
                f"\tat {pkg}.expense.adapter.BeforeEventAdapterImpl.relateReimburse(BeforeEventAdapterImpl.java:83)",
                f"\tat {pkg}.expense.service.impl.ReimburseServiceImpl.handleBeforeEvent(ReimburseServiceImpl.java:164)",
                f"\tat {pkg}.expense.controller.ReimburseController.directReimburse(ReimburseController.java:56)",
                "\tat org.springframework.web.method.support.InvocableHandlerMethod.doInvoke(InvocableHandlerMethod.java:205)",
            ],
            "关联事前申请报销校验不通过",
        ),
        (
            9,
            "RedisCommandTimeoutException@DistributedLockHelper:58",
            [
                "org.springframework.data.redis.RedisSystemException: Redis exception; nested exception is io.lettuce.core.RedisCommandTimeoutException: Command timed out after 3 second(s)",
                "\tat org.springframework.data.redis.connection.lettuce.LettuceExceptionConverter.convert(LettuceExceptionConverter.java:74)",
                "Caused by: io.lettuce.core.RedisCommandTimeoutException: Command timed out after 3 second(s)",
                "\tat io.lettuce.core.internal.ExceptionFactory.createTimeoutException(ExceptionFactory.java:59)",
                "\tat io.lettuce.core.LettuceFutures.awaitOrCancel(LettuceFutures.java:114)",
                f"\tat {pkg}.common.redis.DistributedLockHelper.tryLock(DistributedLockHelper.java:58)",
                f"\tat {pkg}.expense.service.impl.VoucherGenerateService.generateVoucher(VoucherGenerateService.java:104)",
            ],
            "获取分布式锁超时 key=lock:voucher:576697",
        ),
        (
            7,
            "SQLSyntaxErrorException@ReportQueryService:189",
            [
                "org.springframework.jdbc.BadSqlGrammarException: ### Error querying database.  Cause: java.sql.SQLSyntaxErrorException: Unknown column 't.fiscal_year_ext' in 'field list'",
                "\tat org.springframework.jdbc.support.SQLErrorCodeSQLExceptionTranslator.doTranslate(SQLErrorCodeSQLExceptionTranslator.java:239)",
                "Caused by: java.sql.SQLSyntaxErrorException: Unknown column 't.fiscal_year_ext' in 'field list'",
                "\tat com.mysql.cj.jdbc.exceptions.SQLError.createSQLException(SQLError.java:120)",
                f"\tat {pkg}.expense.report.ReportQueryService.querySummary(ReportQueryService.java:189)",
                f"\tat {pkg}.expense.controller.ReportController.exportExcel(ReportController.java:77)",
            ],
            "汇总报表查询SQL语法异常",
        ),
        (
            6,
            "CommunicationsException@HikariPool:multi_caused_by",
            [
                "org.springframework.transaction.CannotCreateTransactionException: Could not open JDBC Connection for transaction",
                "\tat org.springframework.jdbc.datasource.DataSourceTransactionManager.doBegin(DataSourceTransactionManager.java:309)",
                "Suppressed: java.sql.SQLException: Connection is closed",
                "\tat com.zaxxer.hikari.pool.ProxyConnection.checkClosed(ProxyConnection.java:244)",
                "Caused by: com.zaxxer.hikari.pool.HikariPool$PoolInitializationException: Failed to initialize pool: Communications link failure",
                "\tat com.zaxxer.hikari.pool.HikariPool.throwPoolInitializationException(HikariPool.java:596)",
                "Caused by: com.mysql.cj.jdbc.exceptions.CommunicationsException: Communications link failure",
                "\tat com.mysql.cj.jdbc.exceptions.SQLError.createCommunicationsException(SQLError.java:174)",
                f"\tat {pkg}.expense.service.impl.PaymentDispatchService.dispatch(PaymentDispatchService.java:312)",
                "\t... 19 more",
            ],
            "开启数据库事务失败，数据库连接池耗尽或网络闪断",
        ),
        (
            5,
            "MismatchedInputException@InvoiceCallbackController:63",
            [
                "org.springframework.http.converter.HttpMessageNotReadableException: JSON parse error: Cannot deserialize value of type `java.math.BigDecimal` from String \"N/A\"",
                "\tat org.springframework.http.converter.json.AbstractJackson2HttpMessageConverter.readJavaType(AbstractJackson2HttpMessageConverter.java:391)",
                "Caused by: com.fasterxml.jackson.databind.exc.MismatchedInputException: Cannot deserialize value of type `java.math.BigDecimal` from String \"N/A\"",
                "\tat com.fasterxml.jackson.databind.DeserializationContext.reportInputMismatch(DeserializationContext.java:1719)",
                f"\tat {pkg}.expense.controller.InvoiceCallbackController.onTaxNotify(InvoiceCallbackController.java:63)",
            ],
            "税务发票回调报文反序列化失败",
        ),
        (
            4,
            "RejectedExecutionException@AsyncExportExecutor:95",
            [
                "java.util.concurrent.RejectedExecutionException: Task java.util.concurrent.FutureTask@4f8e5c01 rejected from java.util.concurrent.ThreadPoolExecutor@2a1b3c4d[Running, pool size = 16, active threads = 16, queued tasks = 200]",
                "\tat java.base/java.util.concurrent.ThreadPoolExecutor$AbortPolicy.rejectedExecution(ThreadPoolExecutor.java:2065)",
                "\tat java.base/java.util.concurrent.ThreadPoolExecutor.execute(ThreadPoolExecutor.java:1354)",
                f"\tat {pkg}.expense.async.AsyncExportExecutor.submitExportTask(AsyncExportExecutor.java:95)",
                f"\tat {pkg}.expense.controller.ReportController.asyncExport(ReportController.java:112)",
            ],
            "异步导出线程池队列已满，触发拒绝策略",
        ),
        (
            3,
            "IllegalArgumentException@AttachmentSignService:47",
            [
                "java.lang.IllegalArgumentException: Invalid signature token header: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abc123def456",
                f"\tat {pkg}.expense.security.AttachmentSignService.verifyToken(AttachmentSignService.java:47)",
                f"\tat {pkg}.expense.controller.AttachmentController.download(AttachmentController.java:39)",
            ],
            "附件下载验签参数非法",
        ),
        (
            2,
            "OutOfMemoryError@PdfBatchRenderer:201",
            [
                "java.lang.OutOfMemoryError: Java heap space",
                "\tat java.base/java.util.Arrays.copyOf(Arrays.java:3537)",
                "\tat java.base/java.io.ByteArrayOutputStream.ensureCapacity(ByteArrayOutputStream.java:100)",
                f"\tat {pkg}.expense.pdf.PdfBatchRenderer.mergeAttachments(PdfBatchRenderer.java:201)",
                f"\tat {pkg}.expense.service.impl.ArchiveServiceImpl.buildPdfBundle(ArchiveServiceImpl.java:88)",
            ],
            "批量合并电子票据PDF触发堆内存溢出",
        ),
        (
            4,
            "ApplicationErrorLog@PaymentGatewayCallback",
            [],  # Pure ERROR log without stack trace
            "第三方支付网关回调验签失败, orderNo=PAY2026120599182, remoteIp=192.168.10.55, code=SIGN_MISMATCH",
        ),
    ]


def build_normal_templates(pkg: str) -> list[tuple[str, str, str]]:
    """
    Returns (level, logger_short, message_template) for high-volume INFO/DEBUG/WARN logs.
    Includes tricky JSON payloads with `"status":"ERROR"` to test false-positive resistance.
    """
    return [
        ("INFO", f"{pkg}.expense.controller.ReimburseController", '直通报销入参:{"status":"ERROR","agencyId":"576697","amount":1280.50,"currency":"CNY"}'),
        ("INFO", f"{pkg}.expense.service.ReimburseServiceImpl", "完成报销单基础校验, billNo=BX2026120500412, costMs=18, result=PASS"),
        ("INFO", f"{pkg}.expense.service.ExpenseAuditService", "审批流节点流转成功, taskId=ACT_998271, nextNode=DEPT_MANAGER, operator=lihua"),
        ("INFO", f"{pkg}.expense.client.BudgetFeignClient", "查询可用预算指标成功, agencyId=576697, subjectCode=30211, available=458200.00"),
        ("INFO", f"{pkg}.expense.dao.ReimburseMapper", "SQL执行完成: SELECT id, bill_no, status, total_amount FROM t_reimburse_bill WHERE agency_id = 576697 LIMIT 20 (rows=12, 4ms)"),
        ("INFO", f"{pkg}.expense.controller.HealthController", '{"status":"UP","errorCode":0,"components":{"db":{"status":"UP"},"redis":{"status":"UP"}}}'),
        ("INFO", f"{pkg}.expense.mq.VoucherEventConsumer", "消费凭证回写消息成功, msgId=MQ_881726354, partition=3, offset=1029481"),
        ("DEBUG", f"{pkg}.common.filter.AuthTraceFilter", "JWT校验通过, userId=U10293, clientIp=10.12.44.18, uri=/api/v1/reimburse/submit"),
        ("DEBUG", f"{pkg}.expense.cache.DictCacheManager", "本地缓存命中 key=dict:expense_type:2026, ttlRemaining=1420s"),
        ("WARN", f"{pkg}.expense.service.BudgetSyncServiceImpl", "预算服务响应较慢, costMs=1850, thresholdMs=1000, agencyId=576697"),
        ("WARN", f"{pkg}.expense.controller.InvoiceCallbackController", '回调报文缺少可选字段: {"status":"WARNING","errorFlag":false,"invoiceCode":"035002200111"}'),
        ("INFO", f"{pkg}.expense.service.ArchiveServiceImpl", "电子会计档案归档队列状态: pending=14, running=4, completedToday=3920"),
    ]


def level_to_short(level: str) -> str:
    return {"INFO": "I", "DEBUG": "D", "WARN": "W", "ERROR": "E", "FATAL": "F"}.get(level, "I")


def generate_logs(
    output_path: Path,
    target_mb: float,
    log_format: str,
    error_rate: float,
    package_prefix: str,
    line_ending: str,
    with_bom: bool,
    seed: int,
) -> None:
    rng = random.Random(seed)
    target_bytes = int(target_mb * 1024 * 1024)
    eol = "\r\n" if line_ending == "crlf" else "\n"
    eol_bytes = eol.encode("utf-8")

    scenarios = build_exception_scenarios(package_prefix)
    weights = [s[0] for s in scenarios]
    normal_templates = build_normal_templates(package_prefix)
    n_normal = len(normal_templates)

    # Pre-build weighted lookup table (size 1000) for O(1) random selection
    total_w = sum(weights)
    weighted_scenarios: list[tuple[str, list[str], str]] = []
    for w, name, stack, msg in scenarios:
        count = max(1, round(w / total_w * 200))
        weighted_scenarios.extend([(name, stack, msg)] * count)
    n_weighted = len(weighted_scenarios)

    # Pre-join stack traces with chosen line ending for maximum speed
    prejoined_scenarios: list[tuple[str, str, str, int]] = []
    for name, stack, msg in weighted_scenarios:
        if stack:
            joined = eol + eol.join(stack)
            extra_lines = len(stack)
        else:
            joined = ""
            extra_lines = 0
        prejoined_scenarios.append((name, joined, msg, extra_lines))

    threads = [f"http-nio-8080-exec-{i}" for i in range(1, 33)]
    services = [
        "certificate-reimburse-assembly-server",
        "expense-audit-service",
        "budget-sync-worker",
    ]
    trace_prefixes = ["tr-", "tid_", "req-"]

    # Pre-generate a pool of trace IDs to avoid slow hex formatting every line
    trace_pool = [f"{rng.choice(trace_prefixes)}{rng.getrandbits(64):016x}" for _ in range(4096)]
    n_traces = len(trace_pool)

    # Start timestamp
    cur_dt = datetime(2026, 12, 5, 8, 0, 0)
    cur_sec_str = cur_dt.strftime("%Y-%m-%d %H:%M:%S")
    cur_ms = 0

    output_path.parent.mkdir(parents=True, exist_ok=True)
    start_time = time.perf_counter()

    bytes_written = 0
    total_lines = 0
    error_events = 0
    scenario_counts: dict[str, int] = {}

    chunk_lines: list[str] = []
    chunk_bytes_est = 0
    flush_threshold = 4 * 1024 * 1024  # 4 MB chunk buffer

    use_mixed = log_format == "mixed"
    is_bracketed_fixed = log_format == "bracketed"

    rand_fn = rng.random
    randint_fn = rng.randint

    next_report_bytes = max(10 * 1024 * 1024, target_bytes // 10)

    with open(output_path, "wb", buffering=4 * 1024 * 1024) as f:
        if with_bom:
            bom = b"\xef\xbb\xbf"
            f.write(bom)
            bytes_written += len(bom)

        idx = 0
        while bytes_written + chunk_bytes_est < target_bytes:
            idx += 1
            # Advance timestamp by 1..17 ms
            cur_ms += randint_fn(1, 17)
            if cur_ms >= 1000:
                sec_inc, cur_ms = divmod(cur_ms, 1000)
                cur_dt += timedelta(seconds=sec_inc)
                cur_sec_str = cur_dt.strftime("%Y-%m-%d %H:%M:%S")

            ts = f"{cur_sec_str}.{cur_ms:03d}"
            thread = threads[idx & 31]
            trace_id = trace_pool[idx & 4095]
            bracketed = ((idx & 1) == 0) if use_mixed else is_bracketed_fixed

            if rand_fn() < error_rate:
                # Error event
                name, stack_block, msg, extra_lines = prejoined_scenarios[randint_fn(0, n_weighted - 1)]
                error_events += 1
                scenario_counts[name] = scenario_counts.get(name, 0) + 1

                if bracketed:
                    svc = services[idx % 3]
                    line = f"[{ts}] [{svc}] [{thread}] [TID: {trace_id}] [E] [ExpenseHandler:{(idx % 200) + 20}] {msg}{stack_block}{eol}"
                else:
                    line = f"{ts} ERROR [{thread}] traceId={trace_id} {package_prefix}.expense.ExpenseHandler - {msg}{stack_block}{eol}"
                total_lines += 1 + extra_lines
            else:
                # Normal log line
                lvl, logger, msg = normal_templates[randint_fn(0, n_normal - 1)]
                if bracketed:
                    svc = services[idx % 3]
                    short_lvl = level_to_short(lvl)
                    short_cls = logger.rsplit(".", 1)[-1]
                    line = f"[{ts}] [{svc}] [{thread}] [TID: {trace_id}] [{short_lvl}] [{short_cls}:{(idx % 300) + 10}] {msg} reqSeq={idx}{eol}"
                else:
                    line = f"{ts} {lvl:<5} [{thread}] traceId={trace_id} {logger} - {msg} reqSeq={idx}{eol}"
                total_lines += 1

            chunk_lines.append(line)
            chunk_bytes_est += len(line) + 16  # conservative UTF-8 estimate

            if chunk_bytes_est >= flush_threshold:
                data = "".join(chunk_lines).encode("utf-8")
                f.write(data)
                bytes_written += len(data)
                chunk_lines.clear()
                chunk_bytes_est = 0

                if bytes_written >= next_report_bytes:
                    pct = min(100.0, bytes_written / target_bytes * 100.0)
                    elapsed = time.perf_counter() - start_time
                    speed = (bytes_written / (1024 * 1024)) / max(elapsed, 1e-6)
                    print(
                        f"  Progress: {pct:5.1f}% | {bytes_written / (1024 * 1024):7.2f} MB | "
                        f"{total_lines:,} lines | {speed:6.1f} MB/s",
                        flush=True,
                    )
                    next_report_bytes += max(10 * 1024 * 1024, target_bytes // 10)

        if chunk_lines:
            data = "".join(chunk_lines).encode("utf-8")
            f.write(data)
            bytes_written += len(data)
            chunk_lines.clear()

    elapsed = time.perf_counter() - start_time
    final_mb = bytes_written / (1024 * 1024)
    print("\n=== Generation Complete ===")
    print(f"Output file    : {output_path}")
    print(f"File size      : {final_mb:.2f} MB ({bytes_written:,} bytes)")
    print(f"Total lines    : {total_lines:,}")
    print(f"Error events   : {error_events:,} ({len(scenario_counts)} distinct clusters)")
    print(f"Elapsed time   : {elapsed:.2f} s ({final_mb / max(elapsed, 1e-6):.1f} MB/s)")
    print("Cluster breakdown:")
    for name, cnt in sorted(scenario_counts.items(), key=lambda x: -x[1]):
        print(f"  - {name}: {cnt:,}")


def parse_args() -> argparse.Namespace:
    default_dir = Path(__file__).resolve().parent
    parser = argparse.ArgumentParser(
        description="Generate realistic Java production log files for LogPilot testing."
    )
    parser.add_argument(
        "--size-mb",
        type=float,
        default=100.0,
        help="Target log file size in MB (default: 100). E.g. 100, 500, 1024, 5120.",
    )
    parser.add_argument(
        "--output",
        type=str,
        default="",
        help="Output log file path. Defaults to <script_dir>/java_test_<size>mb.log",
    )
    parser.add_argument(
        "--format",
        choices=["mixed", "standard", "bracketed"],
        default="mixed",
        help="Log header format: mixed (default), standard, or bracketed.",
    )
    parser.add_argument(
        "--error-rate",
        type=float,
        default=0.012,
        help="Probability of generating an error event per log entry (default: 0.012).",
    )
    parser.add_argument(
        "--package",
        type=str,
        default="com.bosssoft",
        help="Business package prefix used in stack frames (default: com.bosssoft).",
    )
    parser.add_argument(
        "--line-ending",
        choices=["lf", "crlf"],
        default="lf",
        help="Line ending style: lf (default) or crlf.",
    )
    parser.add_argument(
        "--bom",
        action="store_true",
        help="Prepend UTF-8 BOM at the beginning of the file.",
    )
    parser.add_argument(
        "--seed",
        type=int,
        default=20261205,
        help="Random seed for reproducible test logs (default: 20261205).",
    )
    args = parser.parse_args()

    if not args.output:
        size_label = (
            f"{int(args.size_mb)}mb"
            if args.size_mb == int(args.size_mb)
            else f"{args.size_mb:g}mb"
        )
        args.output = str(default_dir / f"java_test_{size_label}.log")
    return args


def main() -> int:
    #复制到终端中执行  python G:\BaiduNetdiskDownload\test_log\generate_java_logs.py --size-mb 500
    args = parse_args()
    if args.size_mb <= 0:
        print("Error: --size-mb must be > 0", file=sys.stderr)
        return 1
    if not (0.0 <= args.error_rate <= 1.0):
        print("Error: --error-rate must be between 0.0 and 1.0", file=sys.stderr)
        return 1

    print(
        f"Generating ~{args.size_mb:g} MB Java log "
        f"(format={args.format}, error_rate={args.error_rate}, pkg={args.package}, eol={args.line_ending})..."
    )
    generate_logs(
        output_path=Path(args.output),
        target_mb=args.size_mb,
        log_format=args.format,
        error_rate=args.error_rate,
        package_prefix=args.package,
        line_ending=args.line_ending,
        with_bom=args.bom,
        seed=args.seed,
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
