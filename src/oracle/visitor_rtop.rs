// SPDX-License-Identifier: Apache-2.0

use crate::rt::RtOp;

fn is_impure_fs_rtop(op: RtOp) -> bool {
    matches!(
        op,
        RtOp::CliArgCount
            | RtOp::CliArg
            | RtOp::CliHasFlag
            | RtOp::CliFlagOr
            | RtOp::CliEnvOr
            | RtOp::CliEprintln
            | RtOp::CliReadStdin
            | RtOp::CliCwd
            | RtOp::FsReadToString
            | RtOp::FsWrite
            | RtOp::FsAppend
            | RtOp::FsExists
            | RtOp::FsRemove
            | RtOp::FsMkdirAll
            | RtOp::FsListDir
    )
}

fn is_impure_db_rtop(op: RtOp) -> bool {
    matches!(
        op,
        RtOp::DbOpen
            | RtOp::DbClose
            | RtOp::DbKvSet
            | RtOp::DbKvGet
            | RtOp::DbKvHas
            | RtOp::DbKvDel
            | RtOp::DbExec
            | RtOp::DbQuery
            | RtOp::DbQueryJson
            | RtOp::DbBegin
            | RtOp::DbCommit
            | RtOp::DbRollback
            | RtOp::DbExecParams
            | RtOp::DbQueryParams
            | RtOp::PgConnect
            | RtOp::PgExec
            | RtOp::PgQueryJson
            | RtOp::RedisConnect
            | RtOp::RedisSet
            | RtOp::RedisGet
            | RtOp::RedisDel
            | RtOp::DbOpenPool
            | RtOp::PgPoolConnect
            | RtOp::PgPoolExec
            | RtOp::PgPoolQueryJson
    )
}

fn is_impure_net_or_async_rtop(op: RtOp) -> bool {
    is_impure_net_rtop(op) || is_impure_async_ai_rtop(op)
}

fn is_impure_net_rtop(op: RtOp) -> bool {
    matches!(
        op,
        RtOp::HttpServerBind | RtOp::HttpServerAccept | RtOp::HttpServerTryAccept
            | RtOp::HttpServerAcceptTimeout | RtOp::HttpServerServeWorkers | RtOp::HttpServerLocalAddr
            | RtOp::HttpServerIsClosed | RtOp::HttpServerClose | RtOp::HttpServerShutdown
            | RtOp::HttpServerClone | RtOp::HttpReqMethod
            | RtOp::HttpReqPath | RtOp::HttpReqBody | RtOp::HttpReqRemoteAddr
            | RtOp::HttpReqQuery | RtOp::HttpReqHeader | RtOp::HttpReqRespond
            | RtOp::HttpReqRespondBytes | RtOp::HttpGet | RtOp::HttpPostJson
            | RtOp::HttpRequestFull | RtOp::WsChannelOpen | RtOp::WsSend
            | RtOp::WsRecv | RtOp::WsClose
            | RtOp::HttpReqStartSse | RtOp::HttpSseSend | RtOp::HttpSseClose
            | RtOp::HttpSseIsOpen | RtOp::HttpSsePipePost | RtOp::HttpReqUpgradeWs | RtOp::HttpServerBindTls
            | RtOp::HttpClientPoolStats
    )
}

fn is_impure_async_ai_rtop(op: RtOp) -> bool {
    matches!(
        op,
        RtOp::AsyncSleepMs | RtOp::AsyncNowMs | RtOp::AsyncAwaitScalar | RtOp::AsyncAwaitStr
            | RtOp::AsyncAwaitTimeoutMs | RtOp::AsyncMultiAwait | RtOp::AsyncTaskIsDone
            | RtOp::AsyncNumCpus | RtOp::AsyncYieldNow
            | RtOp::ChanNew | RtOp::ChanBounded | RtOp::ChanSendScalar | RtOp::ChanSendStr
            | RtOp::ChanMultiSend | RtOp::ChanRecvScalar | RtOp::ChanRecvStr | RtOp::ChanMultiRecv
            | RtOp::ChanTrySendScalar | RtOp::ChanTrySendStr | RtOp::ChanTrySendMulti | RtOp::ChanTryRecv
            | RtOp::ChanRecvTimeout | RtOp::ChanClose | RtOp::ChanIsClosed
            | RtOp::ChanLen | RtOp::ChanRecvOpt | RtOp::ChanIsEmpty
            | RtOp::AiModelOpenAi | RtOp::AiModelGemini | RtOp::AiModelEndpoint
            | RtOp::AiAsk | RtOp::AiAskSystem | RtOp::AiAskJson
    )
}

fn is_impure_ui_rtop(op: RtOp) -> bool {
    matches!(
        op,
        RtOp::UiMount
            | RtOp::UiEl
            | RtOp::UiSetText
            | RtOp::UiSetAttr
            | RtOp::UiAppend
            | RtOp::UiCanvasClear
            | RtOp::UiCanvasRect
            | RtOp::UiCanvasText
            | RtOp::UiRenderHtml
    )
}

fn is_impure_telemetry_rtop(op: RtOp) -> bool {
    matches!(
        op,
        RtOp::TimeNowUnixSec
            | RtOp::TimeNowUnixMs
            | RtOp::TimeMonotonicNs
            | RtOp::UuidV4
            | RtOp::UuidV7
            | RtOp::LogStructured
    )
}

fn is_impure_sys_rtop(op: RtOp) -> bool {
    matches!(
        op,
        RtOp::SysExec | RtOp::SysExecIn | RtOp::SysExecStdin | RtOp::SysExecStatus
    )
}

pub(super) fn is_impure_io_rtop(op: RtOp) -> bool {
    is_impure_fs_rtop(op)
        || is_impure_db_rtop(op)
        || is_impure_net_or_async_rtop(op)
        || is_impure_ui_rtop(op)
        || is_impure_telemetry_rtop(op)
        || is_impure_sys_rtop(op)
}
