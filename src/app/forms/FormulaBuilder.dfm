object FormulaBuilderFrm: TFormulaBuilderFrm
  Left = 200
  Top = 120
  BorderStyle = bsSingle
  Caption = '@MB:FormulaBuilder'
  ClientHeight = 624
  ClientWidth = 1000
  Color = clBtnFace
  Font.Charset = DEFAULT_CHARSET
  Font.Color = clWindowText
  Font.Height = -11
  Font.Name = 'Tahoma'
  Font.Style = []
  OldCreateOrder = False
  Position = poScreenCenter
  OnShow = FormShow
  OnHide = FormHide
  PixelsPerInch = 96
  TextHeight = 13
  object NameLbl: TLabel
    Left = 12
    Top = 14
    Width = 44
    Height = 13
    Caption = '@MB:Name'
  end
  object NameEdit: TEdit
    Left = 60
    Top = 10
    Width = 200
    Height = 21
    MaxLength = 40
    TabOrder = 0
    Text = 'JIT_MyFormula'
    OnChange = NameEditChange
  end
  object StartLbl: TLabel
    Left = 290
    Top = 14
    Width = 76
    Height = 13
    Caption = '@MB:StartFrom2'
  end
  object StartCmb: TComboBox
    Left = 370
    Top = 10
    Width = 190
    Height = 21
    Style = csDropDownList
    TabOrder = 1
    OnChange = StartCmbChange
    Items.Strings = (
      '@MB:AmazingBox'
      '@MB:Mandelbulb'
      '@MB:MengerSponge'
      '@MB:Empty')
  end
  object AddLbl: TLabel
    Left = 12
    Top = 46
    Width = 200
    Height = 13
    AutoSize = False
    Caption = '@MB:AddAStep'
  end
  object KindList: TListBox
    Left = 12
    Top = 64
    Width = 200
    Height = 300
    ItemHeight = 13
    TabOrder = 2
    OnClick = KindListClick
    OnDblClick = AddBtnClick
  end
  object KindHelp: TLabel
    Left = 12
    Top = 372
    Width = 200
    Height = 96
    AutoSize = False
    WordWrap = True
    Caption = ''
  end
  object AddBtn: TButton
    Left = 12
    Top = 476
    Width = 200
    Height = 28
    Caption = '@MB:Add'
    TabOrder = 3
    OnClick = AddBtnClick
  end
  object ChainLbl: TLabel
    Left = 226
    Top = 46
    Width = 440
    Height = 13
    AutoSize = False
    Caption = '@MB:OneRoundOfTheFormulaTop'
  end
  object ChainList: TListBox
    Left = 226
    Top = 64
    Width = 340
    Height = 196
    ItemHeight = 13
    TabOrder = 4
    OnClick = ChainListClick
  end
  object UpBtn: TButton
    Left = 574
    Top = 64
    Width = 92
    Height = 26
    Caption = '@MB:Up'
    TabOrder = 5
    OnClick = UpBtnClick
  end
  object DownBtn: TButton
    Left = 574
    Top = 96
    Width = 92
    Height = 26
    Caption = '@MB:Down'
    TabOrder = 6
    OnClick = DownBtnClick
  end
  object RemoveBtn: TButton
    Left = 574
    Top = 128
    Width = 92
    Height = 26
    Caption = '@MB:Remove'
    TabOrder = 7
    OnClick = RemoveBtnClick
  end
  object OnCheck: TCheckBox
    Left = 576
    Top = 166
    Width = 90
    Height = 17
    Caption = '@MB:On'
    TabOrder = 8
    OnClick = OnCheckClick
  end
  object Pages: TPageControl
    Left = 226
    Top = 270
    Width = 440
    Height = 346
    ActivePage = SettingsSheet
    TabOrder = 9
    object SettingsSheet: TTabSheet
      Caption = '@MB:Settings'
      object StepNameLbl: TLabel
        Left = 8
        Top = 8
        Width = 420
        Height = 14
        AutoSize = False
        Caption = ''
        Font.Charset = DEFAULT_CHARSET
        Font.Color = clWindowText
        Font.Height = -12
        Font.Name = 'Tahoma'
        Font.Style = [fsBold]
        ParentFont = False
      end
      object StepHelpLbl: TLabel
        Left = 8
        Top = 26
        Width = 420
        Height = 30
        AutoSize = False
        WordWrap = True
        Caption = ''
      end
      object ParLbl1: TLabel
        Left = 8
        Top = 62
        Width = 330
        Height = 13
        AutoSize = False
        Caption = ''
      end
      object ParEdit1: TEdit
        Left = 346
        Top = 78
        Width = 74
        Height = 21
        TabOrder = 13
        Text = ''
        OnChange = ParEditChange
        Tag = 1
      end
      object ParTrack1: TTrackBar
        Left = 4
        Top = 78
        Width = 336
        Height = 24
        Max = 1000
        TabOrder = 14
        ThumbLength = 14
        TickStyle = tsNone
        OnChange = ParTrackChange
        Tag = 1
      end
      object ParPin1: TCheckBox
        Left = 8
        Top = 104
        Width = 412
        Height = 17
        Caption = '@MB:PinToTheFormulaWindow'
        TabOrder = 15
        OnClick = ParPinClick
        Tag = 1
      end
      object ParLbl2: TLabel
        Left = 8
        Top = 126
        Width = 330
        Height = 13
        AutoSize = False
        Caption = ''
      end
      object ParEdit2: TEdit
        Left = 346
        Top = 142
        Width = 74
        Height = 21
        TabOrder = 16
        Text = ''
        OnChange = ParEditChange
        Tag = 2
      end
      object ParTrack2: TTrackBar
        Left = 4
        Top = 142
        Width = 336
        Height = 24
        Max = 1000
        TabOrder = 17
        ThumbLength = 14
        TickStyle = tsNone
        OnChange = ParTrackChange
        Tag = 2
      end
      object ParPin2: TCheckBox
        Left = 8
        Top = 168
        Width = 412
        Height = 17
        Caption = '@MB:PinToTheFormulaWindow'
        TabOrder = 18
        OnClick = ParPinClick
        Tag = 2
      end
      object ParLbl3: TLabel
        Left = 8
        Top = 190
        Width = 330
        Height = 13
        AutoSize = False
        Caption = ''
      end
      object ParEdit3: TEdit
        Left = 346
        Top = 206
        Width = 74
        Height = 21
        TabOrder = 19
        Text = ''
        OnChange = ParEditChange
        Tag = 3
      end
      object ParTrack3: TTrackBar
        Left = 4
        Top = 206
        Width = 336
        Height = 24
        Max = 1000
        TabOrder = 20
        ThumbLength = 14
        TickStyle = tsNone
        OnChange = ParTrackChange
        Tag = 3
      end
      object ParPin3: TCheckBox
        Left = 8
        Top = 232
        Width = 412
        Height = 17
        Caption = '@MB:PinToTheFormulaWindow'
        TabOrder = 21
        OnClick = ParPinClick
        Tag = 3
      end
      object EveryLbl: TLabel
        Left = 8
        Top = 262
        Width = 80
        Height = 13
        Caption = '@MB:RunsEvery'
      end
      object EveryEdit: TEdit
        Left = 92
        Top = 258
        Width = 40
        Height = 21
        TabOrder = 30
        Text = '1'
        OnChange = TimingChange
      end
      object FromLbl: TLabel
        Left = 140
        Top = 262
        Width = 130
        Height = 13
        Caption = '@MB:RoundSFromRound'
      end
      object FromEdit: TEdit
        Left = 276
        Top = 258
        Width = 40
        Height = 21
        TabOrder = 31
        Text = '1'
        OnChange = TimingChange
      end
    end
    object CodeSheet: TTabSheet
      Caption = '@MB:Code'
      ImageIndex = 1
      object PinNoteLbl: TLabel
        Left = 6
        Top = 4
        Width = 420
        Height = 56
        AutoSize = False
        WordWrap = True
        Caption = '@MB:PinnedValuesBecomeNamedParametersOf'
      end
      object CodeMemo: TMemo
        Left = 4
        Top = 62
        Width = 424
        Height = 252
        Font.Charset = ANSI_CHARSET
        Font.Color = clWindowText
        Font.Height = -11
        Font.Name = 'Courier New'
        Font.Style = []
        ParentFont = False
        ReadOnly = True
        ScrollBars = ssBoth
        TabOrder = 0
        WordWrap = False
      end
    end
  end
  object PreviewLbl: TLabel
    Left = 680
    Top = 46
    Width = 300
    Height = 13
    AutoSize = False
    Caption = '@MB:Preview2'
  end
  object PreviewImg: TImage
    Left = 680
    Top = 64
    Width = 308
    Height = 308
    Center = True
  end
  object StatusLbl: TLabel
    Left = 680
    Top = 378
    Width = 308
    Height = 28
    AutoSize = False
    WordWrap = True
    Caption = ''
  end
  object ZoomLbl: TLabel
    Left = 680
    Top = 414
    Width = 60
    Height = 13
    Caption = '@MB:Zoom'
  end
  object ZoomTrack: TTrackBar
    Left = 744
    Top = 410
    Width = 244
    Height = 24
    Max = 100
    Position = 50
    TabOrder = 40
    ThumbLength = 14
    TickStyle = tsNone
    OnChange = ZoomTrackChange
  end
  object ItersLbl: TLabel
    Left = 680
    Top = 442
    Width = 250
    Height = 13
    AutoSize = False
    Caption = '@MB:RoundsPerPointIterations'
  end
  object ItersEdit: TEdit
    Left = 944
    Top = 438
    Width = 44
    Height = 21
    TabOrder = 41
    Text = '12'
    OnChange = ItersEditChange
  end
  object ItersTrack: TTrackBar
    Left = 676
    Top = 462
    Width = 316
    Height = 24
    Min = 2
    Max = 60
    Position = 12
    TabOrder = 42
    ThumbLength = 14
    TickStyle = tsNone
    OnChange = ItersTrackChange
  end
  object UseBtn: TButton
    Left = 680
    Top = 498
    Width = 308
    Height = 30
    Caption = '@MB:UseInFormulaSlot1'
    TabOrder = 43
    OnClick = UseBtnClick
  end
  object ViewCheck: TCheckBox
    Left = 682
    Top = 534
    Width = 306
    Height = 17
    Caption = '@MB:WithThePreviewSView'
    Checked = True
    State = cbChecked
    TabOrder = 46
  end
  object SaveBtn: TButton
    Left = 680
    Top = 562
    Width = 150
    Height = 28
    Caption = '@MB:SaveFormula'
    TabOrder = 44
    OnClick = SaveBtnClick
  end
  object CodeBtn: TButton
    Left = 838
    Top = 562
    Width = 150
    Height = 28
    Caption = '@MB:OpenAsCode'
    TabOrder = 45
    OnClick = CodeBtnClick
  end
end
